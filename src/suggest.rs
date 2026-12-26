use crate::fsutil::{contains_protected, expand_env, expand_rule, inspect_path, is_protected};
use crate::model::{Candidate, Rule, RuleMode, SuggestReport, SCHEMA_VERSION};
use rayon::prelude::*;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

const KEYWORDS: &[&str] = &[
    "cache",
    "caches",
    "cache2",
    "updater",
    "update",
    "log",
    "logs",
    "temp",
    "tmp",
    "crash",
    "dump",
    "addon",
    "addons",
    "playwright",
    "registry",
    "electron",
    "cef",
    "trash",
];

pub fn default_suggest_roots() -> Vec<PathBuf> {
    ["%LOCALAPPDATA%", "%APPDATA%", "%PROGRAMDATA%"]
        .iter()
        .filter_map(|p| expand_env(p).ok())
        .map(PathBuf::from)
        .collect()
}

fn portable_path(p: &str) -> String {
    for var in [
        "LOCALAPPDATA",
        "APPDATA",
        "PROGRAMDATA",
        "USERPROFILE",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "SystemRoot",
    ] {
        if let Ok(val) = std::env::var(var) {
            let v = val.trim_end_matches('\\');
            if p.len() > v.len() && p.as_bytes()[..v.len()].eq_ignore_ascii_case(v.as_bytes()) {
                let rest = &p[v.len()..];
                if rest.starts_with('\\') {
                    return format!("%{var}%{rest}");
                }
            }
        }
    }
    p.to_string()
}

fn short_hash(s: &str) -> String {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.to_ascii_lowercase().hash(&mut h);
    format!("{:08x}", h.finish() as u32)
}

fn is_programdata_or_windows(p: &str) -> bool {
    let lower = p.to_ascii_lowercase();
    let pd = std::env::var("PROGRAMDATA")
        .unwrap_or_else(|_| "C:\\ProgramData".into())
        .to_ascii_lowercase();
    lower.starts_with(&pd) || lower.starts_with("c:\\windows")
}

fn make_rule(path: &str, reason: &str, is_dir: bool) -> Rule {
    let name = Path::new(path)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "candidate".into());
    let lower = name.to_ascii_lowercase();
    let mode = if !is_dir {
        RuleMode::Files
    } else if ["log", "temp", "tmp", "cache"].iter().any(|k| lower.contains(k)) {
        RuleMode::Contents
    } else {
        RuleMode::Dir
    };
    let portable = portable_path(path);
    let requires_admin = is_programdata_or_windows(&portable);
    Rule {
        id: format!("auto-{}", short_hash(&portable)),
        name: format!("候选项: {name}"),
        description: format!("由 suggest 自动生成，请复核后再启用（{reason}）"),
        category: "suggested".into(),
        mode,
        paths: vec![portable],
        requires_admin,
        processes: vec![],
        auto_close_background: false,
        min_age_days: 0,
        enabled: false,
        risk: "medium".into(),
        rebuild_note: "由 suggest 自动生成，请确认删除后是否需要重新下载".into(),
        tested_app_version: String::new(),
        last_verified: String::new(),
    }
}

fn is_under(child: &str, root: &str) -> bool {
    let c = child.trim_end_matches('\\').to_ascii_lowercase();
    let r = root.trim_end_matches('\\').to_ascii_lowercase();
    c == r || c.starts_with(&format!("{r}\\"))
}

struct DirJob {
    path: PathBuf,
    root: String,
    keyword: Option<String>,
}

struct Raw {
    path: PathBuf,
    bytes: u64,
    files: u64,
    root: String,
    keyword: Option<String>,
}

pub fn suggest_roots(roots: &[PathBuf], rules: &[Rule], min_bytes: u64) -> Vec<Candidate> {
    // Existing rule targets, used to mark candidates already covered by a rule.
    let mut rule_targets: Vec<(String, String)> = Vec::new();
    for rule in rules {
        if let Ok(patterns) = expand_rule(rule) {
            for ep in patterns {
                for p in ep.paths {
                    rule_targets.push((rule.id.clone(), p.to_string_lossy().to_string()));
                }
            }
        }
    }

    let mut raws: Vec<Raw> = Vec::new();
    let mut jobs: Vec<DirJob> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for root in roots {
        let rd = match std::fs::read_dir(root) {
            Ok(rd) => rd,
            Err(_) => continue,
        };
        for ent in rd.flatten() {
            let path = ent.path();
            let meta = match std::fs::symlink_metadata(&path) {
                Ok(m) => m,
                Err(_) => continue,
            };
            if crate::fsutil::is_reparse(&meta) {
                continue;
            }
            let path_s = path.to_string_lossy().to_string();
            if !seen.insert(path_s.to_ascii_lowercase()) {
                continue;
            }
            if meta.is_file() {
                if meta.len() < min_bytes {
                    continue;
                }
                let lower = path_s.to_ascii_lowercase();
                raws.push(Raw {
                    path,
                    bytes: meta.len(),
                    files: 1,
                    root: root.to_string_lossy().to_string(),
                    keyword: KEYWORDS
                        .iter()
                        .find(|k| lower.contains(**k))
                        .map(|k| k.to_string()),
                });
            } else if meta.is_dir() {
                let name = ent.file_name().to_string_lossy().to_ascii_lowercase();
                let keyword = KEYWORDS
                    .iter()
                    .find(|k| name.contains(**k))
                    .map(|k| k.to_string());
                jobs.push(DirJob {
                    path,
                    root: root.to_string_lossy().to_string(),
                    keyword,
                });
            }
        }
    }

    let job_results: Vec<Option<Raw>> = jobs
        .par_iter()
        .map(|job| {
            let info = inspect_path(&job.path);
            if info.bytes < min_bytes {
                return None;
            }
            Some(Raw {
                path: job.path.clone(),
                bytes: info.bytes,
                files: info.files,
                root: job.root.clone(),
                keyword: job.keyword.clone(),
            })
        })
        .collect();
    raws.extend(job_results.into_iter().flatten());

    // Rank: keep every keyword-matched candidate, plus the 15 largest.
    let mut order: Vec<usize> = (0..raws.len()).collect();
    order.sort_by(|&a, &b| raws[b].bytes.cmp(&raws[a].bytes));
    let mut chosen: HashSet<usize> = HashSet::new();
    for (rank, &i) in order.iter().enumerate() {
        if raws[i].keyword.is_some() || rank < 15 {
            chosen.insert(i);
        }
    }

    let mut candidates: Vec<Candidate> = Vec::new();
    for i in chosen {
        let raw = &raws[i];
        let path_s = raw.path.to_string_lossy().to_string();
        let protected =
            is_protected(&raw.path).is_some() || contains_protected(&raw.path);
        let covered_by: Vec<String> = rule_targets
            .iter()
            .filter(|(_, target)| is_under(&path_s, target))
            .map(|(id, _)| id.clone())
            .collect();
        let mut covered_by = covered_by;
        covered_by.sort();
        covered_by.dedup();
        let mut reasons = Vec::new();
        if let Some(k) = &raw.keyword {
            reasons.push(format!("名称包含关键字 '{k}'"));
        }
        if order.iter().take(15).any(|&x| x == i) {
            reasons.push(format!("{} 下体积最大的目录之一", raw.root));
        }
        let reason = reasons.join("；");
        let suggested = if protected {
            None
        } else {
            Some(make_rule(&path_s, &reason, raw.path.is_dir()))
        };
        candidates.push(Candidate {
            path: path_s,
            bytes: raw.bytes,
            files: raw.files,
            root: raw.root.clone(),
            reason,
            covered_by,
            protected,
            suggested_rule: suggested,
        });
    }
    candidates.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    candidates.truncate(120);
    candidates
}

pub fn suggest_and_report(
    roots: &[PathBuf],
    rules: &[Rule],
    min_bytes: u64,
    rules_path: &Path,
) -> SuggestReport {
    let started = std::time::Instant::now();
    let started_at = crate::model::now_rfc3339();
    let candidates = suggest_roots(roots, rules, min_bytes);
    SuggestReport {
        schema_version: SCHEMA_VERSION,
        ok: true,
        command: "suggest".to_string(),
        tool_version: crate::model::TOOL_VERSION.to_string(),
        request_id: crate::model::new_request_id(),
        started_at,
        duration_ms: started.elapsed().as_millis() as u64,
        has_errors: false,
        rules_path: rules_path.to_string_lossy().to_string(),
        generated_at: crate::model::now_rfc3339(),
        min_bytes,
        roots: roots.iter().map(|r| r.to_string_lossy().to_string()).collect(),
        candidates,
    }
}
