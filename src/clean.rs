use crate::fsutil::{delete_for_mode, expand_rule, is_protected, DelStats};
use crate::model::{
    format_bytes, CleanReport, Rule, RuleClean, SCHEMA_VERSION,
};
use crate::scan::running_for_rule;
use crate::winutil::{disk_info, kill_pids, list_processes};
use chrono::Local;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

pub fn log_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("DISKCLEAN_LOG_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));
    exe_dir.join("logs")
}

pub fn clean_rules(
    rules: &[Rule],
    selected_ids: &[String],
    admin: bool,
    auto_close: bool,
    rules_path: &Path,
) -> CleanReport {
    let before = disk_info();
    let wanted: HashSet<String> = selected_ids.iter().map(|s| s.to_ascii_lowercase()).collect();
    let mut results = Vec::new();
    let mut procs = list_processes();
    let mut total_freed = 0u64;
    let mut total_deleted = 0u64;
    let mut total_skipped = 0u64;

    for rule in rules {
        if !wanted.is_empty() && !wanted.contains(&rule.id.to_ascii_lowercase()) {
            continue;
        }
        if wanted.is_empty() {
            // Empty selection: treat as all enabled rules (GUI uses explicit ids).
            if !rule.enabled {
                continue;
            }
        }
        if !admin && rule.requires_admin {
            results.push(RuleClean {
                id: rule.id.clone(),
                name: rule.name.clone(),
                status: "skipped_needs_admin".into(),
                freed_bytes: 0,
                deleted_files: 0,
                skipped_files: 0,
                skipped_recent_bytes: 0,
                message: "需要管理员权限".into(),
                errors: vec![],
            });
            continue;
        }

        let running = running_for_rule(rule, &procs);
        if !running.is_empty() {
            let visible = running.iter().any(|p| p.has_window);
            let can_auto = auto_close && rule.auto_close_background && !visible;
            if !can_auto {
                let names: Vec<String> = {
                    let mut n: Vec<String> = running.iter().map(|p| p.name.clone()).collect();
                    n.sort();
                    n.dedup();
                    n
                };
                results.push(RuleClean {
                    id: rule.id.clone(),
                    name: rule.name.clone(),
                    status: "skipped_needs_close".into(),
                    freed_bytes: 0,
                    deleted_files: 0,
                    skipped_files: 0,
                    skipped_recent_bytes: 0,
                    message: if visible {
                        format!("{} 有窗口在运行，请先关闭", names.join(", "))
                    } else {
                        format!("请先关闭 {}", names.join(", "))
                    },
                    errors: vec![],
                });
                continue;
            }
            let pids: Vec<u32> = running.iter().map(|p| p.pid).collect();
            kill_pids(&pids);
            sleep(Duration::from_millis(1200));
            procs = list_processes();
            let still = running_for_rule(rule, &procs);
            if !still.is_empty() {
                let names: Vec<String> = {
                    let mut n: Vec<String> = still.iter().map(|p| p.name.clone()).collect();
                    n.sort();
                    n.dedup();
                    n
                };
                results.push(RuleClean {
                    id: rule.id.clone(),
                    name: rule.name.clone(),
                    status: "skipped_needs_close".into(),
                    freed_bytes: 0,
                    deleted_files: 0,
                    skipped_files: 0,
                    skipped_recent_bytes: 0,
                    message: format!("无法结束后台进程: {}", names.join(", ")),
                    errors: vec![],
                });
                continue;
            }
        }

        let mut del = DelStats::default();
        let mut skipped_recent = 0u64;
        let mut expansion_error: Option<String> = None;
        match expand_rule(rule) {
            Err(e) => expansion_error = Some(e),
            Ok(patterns) => {
                for ep in patterns {
                    for target in ep.paths {
                        if let Some(reason) = is_protected(&target) {
                            del.error(format!("{}: {reason}", target.display()));
                            continue;
                        }
                        delete_for_mode(
                            &target,
                            rule.mode,
                            rule.min_age_days,
                            &mut del,
                            &mut skipped_recent,
                        );
                    }
                }
            }
        }

        let status = if expansion_error.is_some() || (!del.errors.is_empty() && del.freed_bytes == 0 && del.deleted_files == 0) {
            "error".to_string()
        } else if !del.errors.is_empty() {
            "partial".to_string()
        } else {
            "ok".to_string()
        };
        let message = if let Some(e) = expansion_error {
            e
        } else if del.freed_bytes == 0 && skipped_recent > 0 && del.errors.is_empty() {
            "目标太新，已跳过".to_string()
        } else if del.freed_bytes == 0 && del.errors.is_empty() {
            "没有可清理项".to_string()
        } else {
            String::new()
        };
        total_freed += del.freed_bytes;
        total_deleted += del.deleted_files;
        total_skipped += del.skipped_files;
        results.push(RuleClean {
            id: rule.id.clone(),
            name: rule.name.clone(),
            status,
            freed_bytes: del.freed_bytes,
            deleted_files: del.deleted_files,
            skipped_files: del.skipped_files,
            skipped_recent_bytes: skipped_recent,
            message,
            errors: del.errors,
        });
    }

    let after = disk_info();
    let mut report = CleanReport {
        schema_version: SCHEMA_VERSION,
        ok: true,
        admin,
        rules_path: rules_path.to_string_lossy().to_string(),
        cleaned_at: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        disk_before: before,
        disk_after: after,
        freed_bytes: total_freed,
        deleted_files: total_deleted,
        skipped_files: total_skipped,
        rules: results,
        log_path: None,
    };

    if let Err(e) = write_log(&mut report) {
        // Log failure must not hide a successful clean; record it in the report.
        // (No field for it; prepend to first rule message is not appropriate, so
        // leave log_path None; the CLI prints a warning on stderr.)
        let _ = e;
    }
    report
}

fn write_log(report: &mut CleanReport) -> Result<(), String> {
    let dir = log_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let name = format!(
        "clean-{}-{}.json",
        Local::now().format("%Y%m%d-%H%M%S-%3f"),
        std::process::id()
    );
    let path = dir.join(name);
    report.log_path = Some(path.to_string_lossy().to_string());
    let text = serde_json::to_string_pretty(report).map_err(|e| e.to_string())?;
    fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(())
}

pub fn format_clean_text(rep: &CleanReport) -> String {
    let mut s = String::new();
    s.push_str(&format!(
        "DiskClean 清理完成 {}  管理员={}\n",
        rep.cleaned_at,
        if rep.admin { "是" } else { "否" }
    ));
    s.push_str(&format!(
        "释放 {}（{} 个文件，跳过 {} 个被占用文件）；{} 可用 {} -> {}\n",
        format_bytes(rep.freed_bytes),
        rep.deleted_files,
        rep.skipped_files,
        rep.disk_before.drive,
        format_bytes(rep.disk_before.free_bytes),
        format_bytes(rep.disk_after.free_bytes)
    ));
    for r in &rep.rules {
        let extra = if r.message.is_empty() {
            r.errors.first().cloned().unwrap_or_default()
        } else {
            format!("{} {}", r.message, r.errors.first().cloned().unwrap_or_default())
        };
        s.push_str(&format!(
            "{:<22} {:<22} 释放 {:>10}  {}\n",
            r.id,
            r.status,
            format_bytes(r.freed_bytes),
            extra.trim()
        ));
    }
    if let Some(p) = &rep.log_path {
        s.push_str(&format!("日志: {p}\n"));
    }
    s
}
