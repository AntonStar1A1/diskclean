use crate::fsutil::{delete_for_mode, expand_rule, is_protected, DelStats};
use crate::model::{
    format_bytes, new_request_id, now_rfc3339, CleanReport, PlanInfo, Rule, RuleClean,
    SCHEMA_VERSION, TOOL_VERSION,
};
use crate::scan::{running_for_rule, scan_rules};
use crate::winutil::{disk_info, is_critical_process, kill_pids, list_processes};
use chrono::Local;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub enum CleanProgressEvent {
    Started { total: usize },
    RuleStarted {
        completed: usize,
        total: usize,
        rule_name: String,
    },
    RuleFinished {
        completed: usize,
        total: usize,
        rule_name: String,
    },
}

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

fn skipped(rule: &Rule, status: &str, message: &str) -> RuleClean {
    RuleClean {
        id: rule.id.clone(),
        name: rule.name.clone(),
        status: status.into(),
        freed_bytes: 0,
        deleted_files: 0,
        skipped_files: 0,
        skipped_recent_bytes: 0,
        protected_skipped: 0,
        errors_truncated: 0,
        message: message.into(),
        errors: vec![],
    }
}

pub fn clean_rules(
    rules: &[Rule],
    selected_ids: &[String],
    admin: bool,
    auto_close: bool,
    write_log: bool,
    rules_path: &Path,
) -> CleanReport {
    clean_rules_with_progress(
        rules,
        selected_ids,
        admin,
        auto_close,
        write_log,
        rules_path,
        |_| {},
    )
}

pub fn clean_rules_with_progress<F>(
    rules: &[Rule],
    selected_ids: &[String],
    admin: bool,
    auto_close: bool,
    write_log: bool,
    rules_path: &Path,
    mut on_progress: F,
) -> CleanReport
where
    F: FnMut(CleanProgressEvent),
{
    let started = Instant::now();
    let started_at = now_rfc3339();
    let before = disk_info();
    let wanted: HashSet<String> = selected_ids.iter().map(|s| s.to_ascii_lowercase()).collect();
    let selected_rules: Vec<Rule> = rules
        .iter()
        .filter(|rule| {
            if !wanted.is_empty() {
                wanted.contains(&rule.id.to_ascii_lowercase())
            } else {
                rule.enabled
            }
        })
        .cloned()
        .collect();
    let mut results = Vec::new();
    let mut total_freed = 0u64;
    let mut total_deleted = 0u64;
    let mut total_skipped = 0u64;

    let rule_total = selected_rules.len();
    on_progress(CleanProgressEvent::Started {
        total: rule_total,
    });

    for (index, rule) in selected_rules.iter().enumerate() {
        on_progress(CleanProgressEvent::RuleStarted {
            completed: index,
            total: rule_total,
            rule_name: rule.name.clone(),
        });
        if !admin && rule.requires_admin {
            results.push(skipped(rule, "skipped_needs_admin", "需要管理员权限"));
            on_progress(CleanProgressEvent::RuleFinished {
                completed: index + 1,
                total: rule_total,
                rule_name: rule.name.clone(),
            });
            continue;
        }

        // Re-snapshot processes for every rule so a process started between
        // rules is still seen.
        let procs = list_processes();
        let running = running_for_rule(rule, &procs);
        if !running.is_empty() {
            let critical: Vec<String> = {
                let mut n: Vec<String> = running
                    .iter()
                    .filter(|p| is_critical_process(&p.name))
                    .map(|p| p.name.clone())
                    .collect();
                n.sort();
                n.dedup();
                n
            };
            if !critical.is_empty() {
                results.push(skipped(
                    rule,
                    "skipped_needs_close",
                    &format!("规则引用了关键系统进程，已跳过: {}", critical.join(", ")),
                ));
                on_progress(CleanProgressEvent::RuleFinished {
                    completed: index + 1,
                    total: rule_total,
                    rule_name: rule.name.clone(),
                });
                continue;
            }
            let visible = running.iter().any(|p| p.has_window);
            let can_auto = auto_close && rule.auto_close_background && !visible;
            if !can_auto {
                let names: Vec<String> = {
                    let mut n: Vec<String> = running.iter().map(|p| p.name.clone()).collect();
                    n.sort();
                    n.dedup();
                    n
                };
                results.push(skipped(
                    rule,
                    "skipped_needs_close",
                    &if visible {
                        format!("{} 有窗口在运行，请先关闭", names.join(", "))
                    } else {
                        format!("请先关闭 {}", names.join(", "))
                    },
                ));
                on_progress(CleanProgressEvent::RuleFinished {
                    completed: index + 1,
                    total: rule_total,
                    rule_name: rule.name.clone(),
                });
                continue;
            }
            let pids: Vec<u32> = running.iter().map(|p| p.pid).collect();
            kill_pids(&pids);
            sleep(Duration::from_millis(1200));
            let procs_after = list_processes();
            let still = running_for_rule(rule, &procs_after);
            if !still.is_empty() {
                let names: Vec<String> = {
                    let mut n: Vec<String> = still.iter().map(|p| p.name.clone()).collect();
                    n.sort();
                    n.dedup();
                    n
                };
                results.push(skipped(
                    rule,
                    "skipped_needs_close",
                    &format!("无法结束后台进程: {}", names.join(", ")),
                ));
                on_progress(CleanProgressEvent::RuleFinished {
                    completed: index + 1,
                    total: rule_total,
                    rule_name: rule.name.clone(),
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
                            del.skipped_protected += 1;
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

        let status = if expansion_error.is_some()
            || (!del.errors.is_empty() && del.freed_bytes == 0 && del.deleted_files == 0)
        {
            "error".to_string()
        } else if !del.errors.is_empty() || del.skipped_protected > 0 {
            "partial".to_string()
        } else {
            "ok".to_string()
        };
        let message = if let Some(e) = expansion_error {
            e
        } else if del.skipped_protected > 0 {
            format!("{} 个受保护路径已跳过", del.skipped_protected)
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
            protected_skipped: del.skipped_protected,
            errors_truncated: del.errors_truncated,
            message,
            errors: del.errors,
        });
        on_progress(CleanProgressEvent::RuleFinished {
            completed: index + 1,
            total: rule_total,
            rule_name: rule.name.clone(),
        });
    }

    let after = disk_info();
    let rescan = scan_rules(&selected_rules, admin, rules_path);
    let remaining_bytes = rescan.total_bytes;
    let remaining_files = rescan.total_files;
    let has_errors = results
        .iter()
        .any(|r| r.status == "error" || r.status == "partial");
    let mut report = CleanReport {
        schema_version: SCHEMA_VERSION,
        ok: !has_errors,
        command: "clean".to_string(),
        tool_version: TOOL_VERSION.to_string(),
        request_id: new_request_id(),
        started_at,
        duration_ms: started.elapsed().as_millis() as u64,
        has_errors,
        admin,
        rules_path: rules_path.to_string_lossy().to_string(),
        cleaned_at: now_rfc3339(),
        disk_before: before.clone(),
        disk_after: after.clone(),
        freed_bytes: total_freed,
        disk_free_delta_bytes: after.free_bytes as i64 - before.free_bytes as i64,
        remaining_bytes,
        remaining_files,
        deleted_files: total_deleted,
        skipped_files: total_skipped,
        rules: results,
        log_path: None,
    };

    if write_log {
        if let Err(e) = write_log_file(&mut report) {
            eprintln!("警告: 写入清理日志失败: {e}");
        }
    }
    report
}

fn write_log_file(report: &mut CleanReport) -> Result<(), String> {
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
    prune_logs(&dir, 20);
    Ok(())
}

/// Keep at most `keep` newest clean-*.json reports in the log directory.
fn prune_logs(dir: &Path, keep: usize) {
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with("clean-") && name.ends_with(".json") {
                if let Ok(meta) = e.metadata() {
                    if let Ok(modified) = meta.modified() {
                        files.push((modified, e.path()));
                    }
                }
            }
        }
    }
    files.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, p) in files.into_iter().skip(keep) {
        let _ = fs::remove_file(p);
    }
}

pub fn plan_dir() -> PathBuf {
    log_dir().join("plans")
}

pub fn rules_file_hash(path: &Path) -> String {
    match fs::read(path) {
        Ok(bytes) => crate::model::stable_hash(&String::from_utf8_lossy(&bytes)),
        Err(_) => String::new(),
    }
}

/// Digest of the expanded target list for the given rules (order-independent,
/// case-insensitive). Used to detect stale plans.
pub fn target_digest(rules: &[Rule]) -> Result<(String, usize), String> {
    let mut lines: Vec<String> = Vec::new();
    for rule in rules {
        let patterns = expand_rule(rule)?;
        for ep in patterns {
            for p in ep.paths {
                lines.push(format!(
                    "{}|{}|{}",
                    rule.id.to_ascii_lowercase(),
                    rule.mode.as_str(),
                    p.to_string_lossy().to_ascii_lowercase()
                ));
            }
        }
    }
    lines.sort();
    lines.dedup();
    let count = lines.len();
    Ok((crate::model::stable_hash(&lines.join("\n")), count))
}

pub fn create_plan(
    rules: &[Rule],
    rule_ids: &[String],
    rules_path: &Path,
) -> Result<PlanInfo, String> {
    let wanted: HashSet<String> = rule_ids.iter().map(|s| s.to_ascii_lowercase()).collect();
    let selected: Vec<Rule> = rules
        .iter()
        .filter(|r| wanted.contains(&r.id.to_ascii_lowercase()))
        .cloned()
        .collect();
    if selected.is_empty() {
        return Err("no rules selected for plan".into());
    }
    let (target_digest, target_count) = target_digest(&selected)?;
    let id = format!("plan-{}", new_request_id());
    let plan = PlanInfo {
        id: id.clone(),
        created_at: now_rfc3339(),
        expires_at: (chrono::Local::now() + chrono::Duration::minutes(10))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, false),
        rules_path: rules_path.to_string_lossy().to_string(),
        rules_hash: rules_file_hash(rules_path),
        target_digest,
        target_count,
        rule_ids: selected.iter().map(|r| r.id.clone()).collect(),
    };
    let dir = plan_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let text = serde_json::to_string_pretty(&plan).map_err(|e| e.to_string())?;
    fs::write(dir.join(format!("{id}.json")), text).map_err(|e| e.to_string())?;
    Ok(plan)
}

pub fn load_plan(id: &str) -> Result<PlanInfo, String> {
    if id.is_empty()
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("无效的计划 ID".into());
    }
    let path = plan_dir().join(format!("{id}.json"));
    let text = fs::read_to_string(&path).map_err(|e| format!("读取计划失败 {id}: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("解析计划失败: {e}"))
}

/// Verify a plan before execution. Returns the selected rules.
pub fn verify_plan(
    plan: &PlanInfo,
    rules: &[Rule],
    rules_path: &Path,
) -> Result<Vec<Rule>, String> {
    let expires = chrono::DateTime::parse_from_rfc3339(&plan.expires_at)
        .map_err(|e| format!("计划过期时间无效: {e}"))?;
    if chrono::Local::now() > expires {
        return Err("计划已过期，请重新 scan --plan".into());
    }
    if plan.rules_path != rules_path.to_string_lossy() {
        return Err("计划对应的规则文件路径不一致".into());
    }
    let current_hash = rules_file_hash(rules_path);
    if !current_hash.is_empty() && current_hash != plan.rules_hash {
        return Err("规则文件在计划生成后已变化，请重新 scan --plan".into());
    }
    let wanted: HashSet<String> = plan.rule_ids.iter().map(|s| s.to_ascii_lowercase()).collect();
    let selected: Vec<Rule> = rules
        .iter()
        .filter(|r| wanted.contains(&r.id.to_ascii_lowercase()))
        .cloned()
        .collect();
    if selected.len() != plan.rule_ids.len() {
        return Err("计划中的规则已不存在".into());
    }
    let (digest, count) = target_digest(&selected)?;
    if digest != plan.target_digest || count != plan.target_count {
        return Err("目标清单在计划生成后发生变化，请重新 scan --plan".into());
    }
    Ok(selected)
}

pub fn format_clean_text(rep: &CleanReport) -> String {
    let mut s = String::new();
    s.push_str(&format!(
        "DiskClean 清理完成 {}  版本={}  管理员={}\n",
        rep.cleaned_at,
        rep.tool_version,
        if rep.admin { "是" } else { "否" }
    ));
    s.push_str(&format!(
        "释放 {}（{} 个文件，跳过 {} 个被占用文件）；{} 可用 {} -> {}（磁盘增量 {}）\n",
        format_bytes(rep.freed_bytes),
        rep.deleted_files,
        rep.skipped_files,
        rep.disk_before.drive,
        format_bytes(rep.disk_before.free_bytes),
        format_bytes(rep.disk_after.free_bytes),
        format_bytes(rep.disk_free_delta_bytes.max(0) as u64)
    ));
    s.push_str(&format!(
        "清理后复查：剩余可回收 {}（{} 个文件）\n",
        format_bytes(rep.remaining_bytes),
        rep.remaining_files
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
