use crate::fsutil::{
    expand_rule, inspect_path, is_old_enough, is_protected,
};
use crate::model::{
    format_bytes, new_request_id, now_rfc3339, Rule, RuleMode, RuleScan, ScanReport,
    TargetScan, SCHEMA_VERSION, TOOL_VERSION,
};
use crate::suggest::{default_suggest_roots, suggest_roots};
use crate::winutil::{disk_info, is_critical_process, list_processes, ProcInfo};
use rayon::prelude::*;
use std::path::Path;
use std::time::Instant;

pub fn running_for_rule(rule: &Rule, procs: &[ProcInfo]) -> Vec<ProcInfo> {
    let names: Vec<String> = rule
        .processes
        .iter()
        .map(|p| p.trim().to_ascii_lowercase().trim_end_matches(".exe").to_string())
        .collect();
    procs
        .iter()
        .filter(|p| names.iter().any(|n| n == &p.name))
        .cloned()
        .collect()
}

pub fn scan_rules(rules: &[Rule], admin: bool, rules_path: &Path) -> ScanReport {
    scan_internal(rules, admin, rules_path, None)
}

pub fn scan_with_suggestions(
    rules: &[Rule],
    admin: bool,
    rules_path: &Path,
    min_bytes: u64,
) -> ScanReport {
    scan_internal(rules, admin, rules_path, Some(min_bytes))
}

fn scan_internal(
    rules: &[Rule],
    admin: bool,
    rules_path: &Path,
    suggest_min_bytes: Option<u64>,
) -> ScanReport {
    let started = Instant::now();
    let started_at = now_rfc3339();
    let procs = list_processes();
    let mut rule_scans: Vec<RuleScan> = rules
        .par_iter()
        .map(|r| scan_rule(r, admin, &procs))
        .collect();

    // Mark rules whose target sets overlap (same or ancestor/descendant path).
    let paths_of: Vec<Vec<String>> = rule_scans
        .iter()
        .map(|rs| {
            rs.targets
                .iter()
                .filter(|t| t.exists && !t.path.contains('*') && !t.path.contains('?'))
                .map(|t| t.path.trim_end_matches('\\').to_ascii_lowercase())
                .collect()
        })
        .collect();
    for i in 0..rule_scans.len() {
        let mut overlaps = Vec::new();
        for j in 0..rule_scans.len() {
            if i == j {
                continue;
            }
            if paths_of[i].iter().any(|a| {
                paths_of[j].iter().any(|b| {
                    a == b
                        || a.starts_with(&format!("{b}\\"))
                        || b.starts_with(&format!("{a}\\"))
                })
            }) {
                overlaps.push(rule_scans[j].id.clone());
            }
        }
        overlaps.sort();
        overlaps.dedup();
        rule_scans[i].overlaps_with = overlaps;
    }

    let mut total_bytes = 0u64;
    let mut total_files = 0u64;
    let mut total_reclaimable = 0u64;
    for rs in &rule_scans {
        total_bytes += rs.bytes;
        total_files += rs.files;
        if rs.status == "ok" {
            total_reclaimable += rs.bytes;
        }
    }
    let has_errors = rule_scans
        .iter()
        .any(|r| r.status == "error" || r.status == "partial");

    let (candidates, candidates_min_bytes) = if let Some(min_bytes) = suggest_min_bytes {
        let roots = default_suggest_roots();
        (Some(suggest_roots(&roots, rules, min_bytes)), Some(min_bytes))
    } else {
        (None, None)
    };

    ScanReport {
        schema_version: SCHEMA_VERSION,
        ok: !has_errors,
        command: "scan".to_string(),
        tool_version: TOOL_VERSION.to_string(),
        request_id: new_request_id(),
        started_at,
        duration_ms: started.elapsed().as_millis() as u64,
        has_errors,
        admin,
        rules_path: rules_path.to_string_lossy().to_string(),
        scanned_at: now_rfc3339(),
        disk: disk_info(),
        rules: rule_scans,
        total_bytes,
        total_files,
        total_reclaimable_bytes: total_reclaimable,
        candidates,
        candidates_min_bytes,
        plan: None,
    }
}

pub fn scan_rule(rule: &Rule, admin: bool, procs: &[ProcInfo]) -> RuleScan {
    let mut targets = Vec::new();
    let mut total_bytes = 0u64;
    let mut total_files = 0u64;
    let mut skipped_recent = 0u64;
    let mut error_count = 0u64;
    let mut error_messages = Vec::new();

    match expand_rule(rule) {
        Err(e) => {
            return RuleScan {
                id: rule.id.clone(),
                name: rule.name.clone(),
                category: rule.category.clone(),
                mode: rule.mode,
                requires_admin: rule.requires_admin,
                enabled: rule.enabled,
                bytes: 0,
                files: 0,
                targets: vec![],
                status: "error".into(),
                message: e,
                running_processes: vec![],
                skipped_recent_bytes: 0,
                error_count: 1,
                overlaps_with: vec![],
            };
        }
        Ok(patterns) => {
            for ep in patterns {
                if ep.paths.is_empty() {
                    targets.push(TargetScan {
                        path: ep.pattern.clone(),
                        exists: false,
                        bytes: 0,
                        files: 0,
                        status: if ep.wildcard { "no_match".into() } else { "missing".into() },
                        message: if ep.wildcard { "没有匹配项".into() } else { "路径不存在".into() },
                        skipped_recent_bytes: 0,
                        error_count: 0,
                    });
                    continue;
                }
                for path in ep.paths {
                    let ts = scan_target(path.as_path(), rule.mode, rule.min_age_days);
                    if ts.status == "error" || ts.status == "protected" {
                        error_messages.push(ts.message.clone());
                        error_count += ts.error_count.max(1);
                    } else {
                        error_count += ts.error_count;
                    }
                    skipped_recent += ts.skipped_recent_bytes;
                    total_bytes += ts.bytes;
                    total_files += ts.files;
                    targets.push(ts);
                }
            }
        }
    }

    let running = running_for_rule(rule, procs);
    let mut running_names: Vec<String> = running.iter().map(|p| p.name.clone()).collect();
    running_names.sort();
    running_names.dedup();
    let visible = running.iter().any(|p| p.has_window);

    let mut hard_error = targets
        .iter()
        .any(|t| t.status == "error" || t.status == "protected");
    if error_count > 0 && total_bytes == 0 && error_messages.is_empty() {
        hard_error = true;
    }

    let critical_running: Vec<String> = running_names
        .iter()
        .filter(|n| is_critical_process(n))
        .cloned()
        .collect();

    let (status, message) = if !admin && rule.requires_admin {
        (
            "needs_admin".to_string(),
            "需要管理员权限（当前进程未提权），跳过".to_string(),
        )
    } else if !critical_running.is_empty() {
        (
            "needs_close".to_string(),
            format!("规则引用了关键系统进程，已跳过: {}", critical_running.join(", ")),
        )
    } else if !running.is_empty() && visible {
        (
            "needs_close".to_string(),
            format!(
                "请先关闭正在运行的 {}（检测到可见窗口）",
                running_names.join(", ")
            ),
        )
    } else if !running.is_empty() && !rule.auto_close_background {
        (
            "needs_close".to_string(),
            format!("请先关闭正在运行的 {}", running_names.join(", ")),
        )
    } else if !running.is_empty() {
        (
            "ok".to_string(),
            format!("清理时会自动结束后台进程: {}", running_names.join(", ")),
        )
    } else if hard_error && total_bytes == 0 {
        (
            "error".to_string(),
            error_messages
                .first()
                .cloned()
                .unwrap_or_else(|| "扫描失败".to_string()),
        )
    } else if hard_error || error_count > 0 {
        ("partial".to_string(), format!("部分目标无法读取（{error_count} 个错误）"))
    } else if total_bytes == 0 {
        ("ok".to_string(), "无可清理项".to_string())
    } else {
        ("ok".to_string(), String::new())
    };

    RuleScan {
        id: rule.id.clone(),
        name: rule.name.clone(),
        category: rule.category.clone(),
        mode: rule.mode,
        requires_admin: rule.requires_admin,
        enabled: rule.enabled,
        bytes: total_bytes,
        files: total_files,
        targets,
        status,
        message,
        running_processes: running_names,
        skipped_recent_bytes: skipped_recent,
        error_count,
        overlaps_with: vec![],
    }
}

pub fn scan_target(target: &Path, mode: RuleMode, min_age_days: u64) -> TargetScan {
    let path_str = target.to_string_lossy().to_string();
    if let Some(reason) = is_protected(target) {
        return TargetScan {
            path: path_str,
            exists: fs_exists(target),
            bytes: 0,
            files: 0,
            status: "protected".into(),
            message: reason,
            skipped_recent_bytes: 0,
            error_count: 0,
        };
    }
    let meta = match std::fs::symlink_metadata(target) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return TargetScan {
                path: path_str,
                exists: false,
                bytes: 0,
                files: 0,
                status: "missing".into(),
                message: "路径不存在".into(),
                skipped_recent_bytes: 0,
                error_count: 0,
            };
        }
        Err(e) => {
            return TargetScan {
                path: path_str,
                exists: false,
                bytes: 0,
                files: 0,
                status: "error".into(),
                message: e.to_string(),
                skipped_recent_bytes: 0,
                error_count: 1,
            };
        }
    };
    if crate::fsutil::is_reparse(&meta) {
        return TargetScan {
            path: path_str,
            exists: true,
            bytes: 0,
            files: 0,
            status: "skipped_link".into(),
            message: "符号链接/联接点，跳过".into(),
            skipped_recent_bytes: 0,
            error_count: 0,
        };
    }
    match mode {
        RuleMode::Dir | RuleMode::Files => {
            if mode == RuleMode::Files && !meta.is_file() {
                return TargetScan {
                    path: path_str,
                    exists: true,
                    bytes: 0,
                    files: 0,
                    status: "error".into(),
                    message: "期望文件，但目标是目录".into(),
                    skipped_recent_bytes: 0,
                    error_count: 1,
                };
            }
            if mode == RuleMode::Dir && meta.is_file() {
                // A `dir` rule may also target a single file (e.g. cache files).
            }
            let info = inspect_path(target);
            let ok_age = is_old_enough(info.newest, min_age_days);
            if !ok_age {
                return TargetScan {
                    path: path_str,
                    exists: true,
                    bytes: 0,
                    files: 0,
                    status: "skipped_recent".into(),
                    message: format!("最近 {min_age_days} 天内修改过，跳过"),
                    skipped_recent_bytes: info.bytes,
                    error_count: info.errors,
                };
            }
            let status = if info.errors > 0 { "partial" } else { "ok" };
            TargetScan {
                path: path_str,
                exists: true,
                bytes: info.bytes,
                files: info.files,
                status: status.into(),
                message: if info.errors > 0 {
                    format!("{} 个条目无法读取", info.errors)
                } else {
                    String::new()
                },
                skipped_recent_bytes: 0,
                error_count: info.errors,
            }
        }
        RuleMode::Contents => {
            if !meta.is_dir() {
                return TargetScan {
                    path: path_str,
                    exists: true,
                    bytes: 0,
                    files: 0,
                    status: "error".into(),
                    message: "期望目录，但目标是文件".into(),
                    skipped_recent_bytes: 0,
                    error_count: 1,
                };
            }
            let mut bytes = 0u64;
            let mut files = 0u64;
            let mut errs = 0u64;
            let mut recent = 0u64;
            let mut children = 0u64;
            match std::fs::read_dir(target) {
                Ok(rd) => {
                    for e in rd {
                        let Ok(e) = e else {
                            errs += 1;
                            continue;
                        };
                        children += 1;
                        let child = e.path();
                        if is_protected(&child).is_some() {
                            continue;
                        }
                        let info = inspect_path(&child);
                        errs += info.errors;
                        if is_old_enough(info.newest, min_age_days) {
                            bytes += info.bytes;
                            files += info.files;
                        } else {
                            recent += info.bytes;
                        }
                    }
                }
                Err(e) => {
                    return TargetScan {
                        path: path_str,
                        exists: true,
                        bytes: 0,
                        files: 0,
                        status: "error".into(),
                        message: e.to_string(),
                        skipped_recent_bytes: 0,
                        error_count: 1,
                    };
                }
            }
            let status = if errs > 0 {
                "partial"
            } else if children == 0 {
                "ok"
            } else {
                "ok"
            };
            TargetScan {
                path: path_str,
                exists: true,
                bytes,
                files,
                status: status.into(),
                message: if errs > 0 {
                    format!("{errs} 个条目无法读取")
                } else {
                    String::new()
                },
                skipped_recent_bytes: recent,
                error_count: errs,
            }
        }
    }
}

fn fs_exists(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok()
}

/// Human-readable summary of a scan (used by the CLI).
pub fn format_scan_text(rep: &ScanReport) -> String {
    let mut s = String::new();
    s.push_str(&format!(
        "DiskClean 扫描 {}  管理员={}  {} 可用 {} / {}\n",
        rep.scanned_at,
        if rep.admin { "是" } else { "否" },
        rep.disk.drive,
        format_bytes(rep.disk.free_bytes),
        format_bytes(rep.disk.total_bytes)
    ));
    s.push_str(&format!(
        "{:<22} {:>10} {:>10} {:<10} {}\n",
        "ID", "大小", "文件数", "状态", "说明"
    ));
    for r in &rep.rules {
        let msg = if r.message.is_empty() {
            r.name.clone()
        } else {
            format!("{} — {}", r.name, r.message)
        };
        s.push_str(&format!(
            "{:<22} {:>10} {:>10} {:<10} {}\n",
            r.id,
            format_bytes(r.bytes),
            r.files,
            r.status,
            msg
        ));
    }
    s.push_str(&format!(
        "合计可回收 {}（{} 个文件）；全部规则潜在 {}；可立即清理 {}（仅状态 ok 的规则）\n",
        format_bytes(rep.total_reclaimable_bytes),
        rep.total_files,
        format_bytes(rep.total_bytes),
        format_bytes(rep.total_reclaimable_bytes)
    ));
    s
}
