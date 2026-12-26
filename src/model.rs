use serde::{Deserialize, Serialize};

pub const SCHEMA_VERSION: u32 = 2;
pub const TOOL_VERSION: &str = env!("CARGO_PKG_VERSION");

/// How a matched path is removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuleMode {
    /// Delete the matched entry itself (directory or file).
    Dir,
    /// Delete everything inside the matched directory, keep the directory.
    Contents,
    /// Delete each matched file.
    Files,
}

impl RuleMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            RuleMode::Dir => "dir",
            RuleMode::Contents => "contents",
            RuleMode::Files => "files",
        }
    }
}

pub fn default_true() -> bool {
    true
}

/// One cleanup rule. Paths use `%VAR%` environment variables and `*` / `?`
/// wildcards (wildcards match a single path segment, case-insensitive).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub category: String,
    pub mode: RuleMode,
    pub paths: Vec<String>,
    /// Rule cannot run without an elevated (administrator) process.
    #[serde(default)]
    pub requires_admin: bool,
    /// Process names (without `.exe`, lowercase) that must not be running while
    /// this rule cleans. Background-only processes may be terminated first when
    /// `auto_close_background` is set; a visible window means the user has to
    /// close the app, and the rule is skipped.
    #[serde(default)]
    pub processes: Vec<String>,
    #[serde(default)]
    pub auto_close_background: bool,
    /// Only remove entries whose newest content (or own mtime) is at least this
    /// many days old. 0 = no age limit.
    #[serde(default)]
    pub min_age_days: u64,
    /// Default check state in the GUI and included in `--all`.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// low / medium / high (informational; shown in the GUI).
    #[serde(default)]
    pub risk: String,
    /// What the user should expect after deleting this cache.
    #[serde(default)]
    pub rebuild_note: String,
    /// Application version the rule was last verified against (informational).
    #[serde(default)]
    pub tested_app_version: String,
    /// Last verification date, e.g. 2026-12-26 (informational).
    #[serde(default)]
    pub last_verified: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleFile {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub rules: Vec<Rule>,
}

pub fn default_version() -> u32 {
    1
}

impl RuleFile {
    pub fn new(rules: Vec<Rule>) -> Self {
        Self { version: 1, rules }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorInfo {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskInfo {
    pub drive: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TargetScan {
    pub path: String,
    pub exists: bool,
    pub bytes: u64,
    pub files: u64,
    /// ok | missing | no_match | skipped_recent | protected | error | partial | skipped_link
    pub status: String,
    pub message: String,
    #[serde(default)]
    pub skipped_recent_bytes: u64,
    #[serde(default)]
    pub error_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuleScan {
    pub id: String,
    pub name: String,
    pub category: String,
    pub mode: RuleMode,
    pub requires_admin: bool,
    pub enabled: bool,
    pub bytes: u64,
    pub files: u64,
    pub targets: Vec<TargetScan>,
    /// ok | partial | error | needs_admin | needs_close
    pub status: String,
    pub message: String,
    pub running_processes: Vec<String>,
    #[serde(default)]
    pub skipped_recent_bytes: u64,
    #[serde(default)]
    pub error_count: u64,
    #[serde(default)]
    pub overlaps_with: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Candidate {
    pub path: String,
    pub bytes: u64,
    pub files: u64,
    pub root: String,
    pub reason: String,
    pub covered_by: Vec<String>,
    pub protected: bool,
    pub suggested_rule: Option<Rule>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanInfo {
    pub id: String,
    pub created_at: String,
    pub expires_at: String,
    pub rules_path: String,
    pub rules_hash: String,
    pub target_digest: String,
    pub target_count: usize,
    pub rule_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanReport {
    pub schema_version: u32,
    pub ok: bool,
    pub command: String,
    pub tool_version: String,
    pub request_id: String,
    pub started_at: String,
    pub duration_ms: u64,
    pub has_errors: bool,
    pub admin: bool,
    pub rules_path: String,
    pub scanned_at: String,
    pub disk: DiskInfo,
    pub rules: Vec<RuleScan>,
    pub total_bytes: u64,
    pub total_files: u64,
    pub total_reclaimable_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub candidates: Option<Vec<Candidate>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub candidates_min_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<PlanInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuleClean {
    pub id: String,
    pub name: String,
    /// ok | partial | error | skipped_needs_admin | skipped_needs_close
    pub status: String,
    pub freed_bytes: u64,
    pub deleted_files: u64,
    pub skipped_files: u64,
    pub skipped_recent_bytes: u64,
    #[serde(default)]
    pub protected_skipped: u64,
    #[serde(default)]
    pub errors_truncated: u64,
    pub message: String,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanReport {
    pub schema_version: u32,
    pub ok: bool,
    pub command: String,
    pub tool_version: String,
    pub request_id: String,
    pub started_at: String,
    pub duration_ms: u64,
    pub has_errors: bool,
    pub admin: bool,
    pub rules_path: String,
    pub cleaned_at: String,
    pub disk_before: DiskInfo,
    pub disk_after: DiskInfo,
    pub freed_bytes: u64,
    pub disk_free_delta_bytes: i64,
    pub remaining_bytes: u64,
    pub remaining_files: u64,
    pub deleted_files: u64,
    pub skipped_files: u64,
    pub rules: Vec<RuleClean>,
    pub log_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SuggestReport {
    pub schema_version: u32,
    pub ok: bool,
    pub command: String,
    pub tool_version: String,
    pub request_id: String,
    pub started_at: String,
    pub duration_ms: u64,
    pub has_errors: bool,
    pub rules_path: String,
    pub generated_at: String,
    pub min_bytes: u64,
    pub roots: Vec<String>,
    pub candidates: Vec<Candidate>,
}

pub fn format_bytes(n: u64) -> String {
    const K: f64 = 1024.0;
    if n < 1024 {
        return format!("{n} B");
    }
    let mut v = n as f64;
    let units = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut i = 0usize;
    while v >= K && i < units.len() - 1 {
        v /= K;
        i += 1;
    }
    if v >= 100.0 {
        format!("{v:.0} {}", units[i])
    } else {
        format!("{v:.1} {}", units[i])
    }
}

pub fn now_rfc3339() -> String {
    chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, false)
}

pub fn new_request_id() -> String {
    format!(
        "{}-{}",
        chrono::Local::now().format("%Y%m%d%H%M%S%3f"),
        std::process::id()
    )
}

/// Stable 64-bit FNV-1a hash used for plan/digest matching (not security).
pub fn stable_hash(s: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

#[cfg(test)]
mod tests {
    use super::format_bytes;

    #[test]
    fn formats_units() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(1023), "1023 B");
        assert_eq!(format_bytes(1024), "1.0 KB");
        assert_eq!(format_bytes(1024 * 1024), "1.0 MB");
        assert_eq!(format_bytes(1024 * 1024 * 1024), "1.0 GB");
        assert_eq!(format_bytes(39019192320), "36.3 GB");
    }
}
