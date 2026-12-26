use crate::model::{Rule, RuleMode};
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use windows_sys::Win32::Storage::FileSystem::{GetFullPathNameW, GetLongPathNameW};

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

#[derive(Debug, Clone)]
pub struct ExpandedPattern {
    pub pattern: String,
    pub paths: Vec<PathBuf>,
    pub wildcard: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Inspect {
    pub bytes: u64,
    pub files: u64,
    pub newest: Option<SystemTime>,
    pub errors: u64,
}

#[derive(Debug, Clone, Default)]
pub struct DelStats {
    pub freed_bytes: u64,
    pub deleted_files: u64,
    pub skipped_files: u64,
    pub skipped_protected: u64,
    pub errors_truncated: u64,
    pub errors: Vec<String>,
}

impl DelStats {
    pub fn error(&mut self, msg: String) {
        if self.errors.len() < 30 {
            self.errors.push(msg);
        } else {
            self.errors_truncated += 1;
        }
    }
}

pub fn is_reparse(meta: &fs::Metadata) -> bool {
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

pub fn normalize_slashes(s: &str) -> String {
    s.replace('/', "\\")
}

pub fn trim_trailing_sep(s: &str) -> String {
    let n = normalize_slashes(s);
    if n.len() > 3 {
        n.trim_end_matches('\\').to_string()
    } else {
        n
    }
}

/// Expand `%NAME%` environment variables; errors on an unknown variable.
pub fn expand_env(s: &str) -> Result<String, String> {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '%' {
            if let Some(pos) = chars[i + 1..].iter().position(|&c| c == '%') {
                let name: String = chars[i + 1..i + 1 + pos].iter().collect();
                if name.is_empty() {
                    out.push('%');
                    i += 1;
                    continue;
                }
                match std::env::var(&name) {
                    Ok(v) => out.push_str(&v),
                    Err(_) => return Err(format!("环境变量未设置: %{name}%")),
                }
                i += pos + 2;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    Ok(out.replace('/', "\\"))
}

pub fn wildcard_match(text: &str, pattern: &str) -> bool {
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let (mut ti, mut pi) = (0usize, 0usize);
    let mut star: Option<usize> = None;
    let mut mark = 0usize;
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            ti += 1;
            pi += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

pub fn pattern_has_wildcards(s: &str) -> bool {
    s.contains('*') || s.contains('?')
}

/// Split an absolute Windows path into (root, segments). Root is like `C:\`.
pub fn split_abs(s: &str) -> (String, Vec<String>) {
    let s = normalize_slashes(s);
    let s = s.trim();
    if s.len() >= 2 && s.as_bytes()[1] == b':' {
        let root = format!("{}\\", &s[..2]);
        let rest = if s.len() > 3 { &s[3..] } else { "" };
        let segs = rest
            .split('\\')
            .filter(|x| !x.is_empty())
            .map(|x| x.to_string())
            .collect();
        (root, segs)
    } else if let Some(rest) = s.strip_prefix("\\\\") {
        let segs = rest
            .split('\\')
            .filter(|x| !x.is_empty())
            .map(|x| x.to_string())
            .collect();
        ("\\\\".to_string(), segs)
    } else {
        let segs = s
            .split('\\')
            .filter(|x| !x.is_empty())
            .map(|x| x.to_string())
            .collect();
        ("".to_string(), segs)
    }
}

pub fn match_path_pattern(path: &str, pattern: &str) -> bool {
    let ep = match expand_env(pattern) {
        Ok(v) => v,
        Err(_) => return false,
    };
    let (proot, psegs) = split_abs(&ep);
    let (path_root, path_segs) = split_abs(&path);
    if !proot.eq_ignore_ascii_case(&path_root) || psegs.len() != path_segs.len() {
        return false;
    }
    psegs
        .iter()
        .zip(path_segs.iter())
        .all(|(pattern_seg, path_seg)| wildcard_match(path_seg, pattern_seg))
}

/// Check that a Windows path is a plain drive-letter absolute path and has no
/// dangerous aliases (`.`, `..`, trailing dot/space, device/UNC prefixes).
/// Returns the normalized string (wildcards are preserved, not resolved).
pub fn normalize_rule_pattern(pattern: &str) -> Result<(String, bool), String> {
    let expanded = expand_env(pattern)?;
    let s = normalize_slashes(&expanded);
    if s.starts_with("\\\\") {
        return Err(format!("不支持 UNC 或设备路径: {pattern}"));
    }
    let b = s.as_bytes();
    if b.len() < 3 || !b[0].is_ascii_alphabetic() || b[1] != b':' || b[2] != b'\\' {
        return Err(format!("路径必须是盘符绝对路径（如 C:\\...）: {pattern}"));
    }
    let mut segs = Vec::new();
    for seg in s[3..].split('\\') {
        if seg.is_empty() {
            continue;
        }
        if seg == "." || seg == ".." {
            return Err(format!("路径不能包含 . 或 .. 段: {pattern}"));
        }
        if seg.ends_with('.') || seg.ends_with(' ') {
            return Err(format!("路径段不能以点或空格结尾: {pattern}"));
        }
        if seg
            .chars()
            .any(|c| matches!(c, ':' | '<' | '>' | '"' | '|' | '\0') || c.is_control())
        {
            return Err(format!("路径段包含非法字符: {pattern}"));
        }
        segs.push(seg.to_string());
    }
    if segs.is_empty() {
        return Err(format!("规则不能指向磁盘根目录: {pattern}"));
    }
    let normalized = format!("{}\\{}", &s[..2], segs.join("\\"));
    Ok((normalized, pattern_has_wildcards(&expanded)))
}

/// Convert a path to its long/full form via Win32 (used for protection checks).
/// Wildcard strings are returned unchanged. Falls back to the lexical form
/// when the path does not exist yet.
pub fn long_path_for_protection(path: &str) -> String {
    let raw = normalize_slashes(path);
    if pattern_has_wildcards(&raw) {
        return raw;
    }
    let w: Vec<u16> = raw.encode_utf16().chain(std::iter::once(0)).collect();
    let mut full = Vec::<u16>::new();
    unsafe {
        let n = GetFullPathNameW(w.as_ptr(), 0, std::ptr::null_mut(), std::ptr::null_mut());
        if n > 0 {
            let mut buf = vec![0u16; n as usize + 1];
            let n2 = GetFullPathNameW(
                w.as_ptr(),
                buf.len() as u32,
                buf.as_mut_ptr(),
                std::ptr::null_mut(),
            );
            if n2 > 0 && (n2 as usize) < buf.len() {
                full = buf[..n2 as usize].to_vec();
            }
        }
    }
    if full.is_empty() {
        return raw;
    }
    let mut long_buf: Vec<u16> = Vec::new();
    unsafe {
        let n = GetLongPathNameW(full.as_ptr(), std::ptr::null_mut(), 0);
        if n > 0 {
            let mut buf = vec![0u16; n as usize + 1];
            let n2 = GetLongPathNameW(full.as_ptr(), buf.as_mut_ptr(), buf.len() as u32);
            if n2 > 0 && (n2 as usize) < buf.len() {
                long_buf = buf[..n2 as usize].to_vec();
            }
        }
    }
    if !long_buf.is_empty() {
        return String::from_utf16_lossy(&long_buf);
    }
    String::from_utf16_lossy(&full)
}

/// Expand a rule path pattern (env + segment wildcards) to existing paths.
/// Literal patterns are returned even when missing (exists=false is reported
/// by the scanner). Wildcard patterns only return existing matches.
pub fn expand_pattern(pattern: &str) -> Result<(Vec<PathBuf>, bool), String> {
    let (expanded, wildcard) = normalize_rule_pattern(pattern)?;
    let (root, segs) = split_abs(&expanded);
    if root.is_empty() {
        return Err(format!("路径必须是绝对路径: {pattern}"));
    }
    let mut current = vec![PathBuf::from(&root)];
    for seg in &segs {
        let mut next = Vec::new();
        if pattern_has_wildcards(seg) {
            for base in &current {
                if let Ok(meta) = fs::symlink_metadata(base) {
                    if is_reparse(&meta) {
                        continue;
                    }
                }
                if let Ok(rd) = fs::read_dir(base) {
                    for ent in rd.flatten() {
                        let name = ent.file_name().to_string_lossy().to_string();
                        if wildcard_match(&name, seg) {
                            next.push(ent.path());
                        }
                    }
                }
            }
        } else {
            for base in &current {
                next.push(base.join(seg));
            }
        }
        current = next;
        if current.is_empty() {
            break;
        }
    }
    if wildcard {
        current.retain(|p| fs::symlink_metadata(p).is_ok());
    }
    Ok((current, wildcard))
}

pub fn expand_rule(rule: &Rule) -> Result<Vec<ExpandedPattern>, String> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for pat in &rule.paths {
        let (paths, wildcard) = expand_pattern(pat)?;
        let mut unique = Vec::new();
        for p in paths {
            let key = p.to_string_lossy().to_ascii_lowercase();
            if seen.insert(key) {
                unique.push(p);
            }
        }
        out.push(ExpandedPattern {
            pattern: pat.clone(),
            paths: unique,
            wildcard,
        });
    }
    Ok(out)
}

fn is_under_str(child: &str, root: &str) -> bool {
    let c = trim_trailing_sep(child).to_ascii_lowercase();
    let r = trim_trailing_sep(root).to_ascii_lowercase();
    if c == r {
        return true;
    }
    if r.ends_with('\\') {
        c.starts_with(&r)
    } else {
        c.starts_with(&format!("{r}\\"))
    }
}

fn ancestor_strings(path: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = trim_trailing_sep(path);
    loop {
        out.push(cur.clone());
        let trimmed = cur.trim_end_matches('\\');
        match trimmed.rfind('\\') {
            Some(pos) if pos >= 3 => cur = trimmed[..pos].to_string(),
            Some(pos) if pos == 2 && trimmed.as_bytes().get(1) == Some(&b':') => break,
            _ => break,
        }
    }
    out
}

fn path_allowed(path: &str, allow_patterns: &[&str]) -> bool {
    let ancestors = ancestor_strings(path);
    for pat in allow_patterns {
        let ep = match expand_env(pat) {
            Ok(v) => trim_trailing_sep(&v),
            Err(_) => continue,
        };
        if match_path_pattern(path, &ep) {
            return true;
        }
        for anc in &ancestors {
            if match_path_pattern(anc, &ep) {
                return true;
            }
        }
    }
    false
}

struct ProtectSpec {
    root: &'static str,
    allow: &'static [&'static str],
}

fn protect_specs() -> Vec<ProtectSpec> {
    vec![
        ProtectSpec {
            root: "%LOCALAPPDATA%\\Programs",
            allow: &["%LOCALAPPDATA%\\Programs\\.@*-aidesktop.ready-*"],
        },
        ProtectSpec {
            root: "C:\\Users",
            allow: &[
                "%USERPROFILE%\\AppData",
                "%USERPROFILE%\\.npm",
                "%USERPROFILE%\\.cargo\\registry\\cache",
                "%USERPROFILE%\\.cargo\\registry\\src",
            ],
        },
        ProtectSpec {
            root: "%USERPROFILE%",
            allow: &[
                "%USERPROFILE%\\AppData",
                "%USERPROFILE%\\.npm",
                "%USERPROFILE%\\.cargo\\registry\\cache",
                "%USERPROFILE%\\.cargo\\registry\\src",
            ],
        },
        ProtectSpec {
            root: "%APPDATA%\\npm",
            allow: &["%APPDATA%\\npm\\node_modules\\@anthropic-ai\\.claude-code-*"],
        },
        ProtectSpec {
            root: "%APPDATA%\\Tencent",
            allow: &[
                "%APPDATA%\\Tencent\\xwechat\\log\\*.xlog",
                "%APPDATA%\\Tencent\\xwechat\\radium\\web\\profiles\\*\\Cache",
                "%APPDATA%\\Tencent\\xwechat\\radium\\web\\profiles\\*\\Code Cache",
                "%APPDATA%\\Tencent\\xwechat\\radium\\web\\profiles\\*\\GPUCache",
                "%APPDATA%\\Tencent\\xwechat\\radium\\web\\profiles\\*\\DawnGraphiteCache",
                "%APPDATA%\\Tencent\\xwechat\\radium\\web\\profiles\\*\\DawnWebGPUCache",
                "%APPDATA%\\Tencent\\xwechat\\radium\\web\\profiles\\*\\Service Worker\\CacheStorage",
                "%APPDATA%\\Tencent\\xwechat\\radium\\web\\profiles\\*\\Service Worker\\ScriptCache",
            ],
        },
        ProtectSpec {
            root: "%APPDATA%\\kingsoft",
            allow: &[
                "%APPDATA%\\kingsoft\\wps\\addons\\pool",
                "%APPDATA%\\kingsoft\\wps\\addons\\data",
            ],
        },
        ProtectSpec {
            root: "%APPDATA%\\Microsoft",
            allow: &[],
        },
        ProtectSpec {
            root: "%APPDATA%\\Mozilla",
            allow: &[],
        },
        ProtectSpec {
            root: "%APPDATA%\\Code",
            allow: &[
                "%APPDATA%\\Code\\Cache",
                "%APPDATA%\\Code\\Code Cache",
                "%APPDATA%\\Code\\GPUCache",
                "%APPDATA%\\Code\\CachedData",
                "%APPDATA%\\Code\\CachedExtensionVSIXs",
                "%APPDATA%\\Code\\DawnCache",
                "%APPDATA%\\Code\\DawnGraphiteCache",
                "%APPDATA%\\Code\\DawnWebGPUCache",
                "%APPDATA%\\Code\\Service Worker\\CacheStorage",
                "%APPDATA%\\Code\\Service Worker\\ScriptCache",
            ],
        },
        ProtectSpec {
            root: "%APPDATA%\\discord",
            allow: &[
                "%APPDATA%\\discord\\Cache",
                "%APPDATA%\\discord\\Code Cache",
                "%APPDATA%\\discord\\GPUCache",
                "%APPDATA%\\discord\\Service Worker\\CacheStorage",
                "%APPDATA%\\discord\\Service Worker\\ScriptCache",
                "%APPDATA%\\discord\\Partitions\\*\\Cache",
                "%APPDATA%\\discord\\Partitions\\*\\Code Cache",
                "%APPDATA%\\discord\\Partitions\\*\\GPUCache",
            ],
        },
        ProtectSpec {
            root: "%APPDATA%\\Slack",
            allow: &[
                "%APPDATA%\\Slack\\Cache",
                "%APPDATA%\\Slack\\Code Cache",
                "%APPDATA%\\Slack\\GPUCache",
                "%APPDATA%\\Slack\\Service Worker\\CacheStorage",
                "%APPDATA%\\Slack\\Service Worker\\ScriptCache",
                "%APPDATA%\\Slack\\Partitions\\*\\Cache",
                "%APPDATA%\\Slack\\Partitions\\*\\Code Cache",
                "%APPDATA%\\Slack\\Partitions\\*\\GPUCache",
            ],
        },
        ProtectSpec {
            root: "%LOCALAPPDATA%\\Google",
            allow: &[
                "%LOCALAPPDATA%\\Google\\Chrome\\User Data\\*\\Cache",
                "%LOCALAPPDATA%\\Google\\Chrome\\User Data\\*\\Code Cache",
                "%LOCALAPPDATA%\\Google\\Chrome\\User Data\\*\\GPUCache",
                "%LOCALAPPDATA%\\Google\\Chrome\\User Data\\*\\Service Worker\\CacheStorage",
                "%LOCALAPPDATA%\\Google\\Chrome\\User Data\\*\\Service Worker\\ScriptCache",
                "%LOCALAPPDATA%\\Google\\Chrome\\User Data\\GrShaderCache",
                "%LOCALAPPDATA%\\Google\\Chrome\\User Data\\ShaderCache",
            ],
        },
        ProtectSpec {
            root: "%LOCALAPPDATA%\\Chromium",
            allow: &[],
        },
        ProtectSpec {
            root: "%LOCALAPPDATA%\\Packages",
            allow: &[],
        },
        ProtectSpec {
            root: "%LOCALAPPDATA%\\BraveSoftware",
            allow: &[
                "%LOCALAPPDATA%\\BraveSoftware\\Brave-Browser\\User Data\\*\\Cache",
                "%LOCALAPPDATA%\\BraveSoftware\\Brave-Browser\\User Data\\*\\Code Cache",
                "%LOCALAPPDATA%\\BraveSoftware\\Brave-Browser\\User Data\\*\\GPUCache",
                "%LOCALAPPDATA%\\BraveSoftware\\Brave-Browser\\User Data\\*\\Service Worker\\CacheStorage",
                "%LOCALAPPDATA%\\BraveSoftware\\Brave-Browser\\User Data\\*\\Service Worker\\ScriptCache",
                "%LOCALAPPDATA%\\BraveSoftware\\Brave-Browser\\User Data\\GrShaderCache",
                "%LOCALAPPDATA%\\BraveSoftware\\Brave-Browser\\User Data\\ShaderCache",
            ],
        },
        ProtectSpec {
            root: "%LOCALAPPDATA%\\Vivaldi",
            allow: &[
                "%LOCALAPPDATA%\\Vivaldi\\User Data\\*\\Cache",
                "%LOCALAPPDATA%\\Vivaldi\\User Data\\*\\Code Cache",
                "%LOCALAPPDATA%\\Vivaldi\\User Data\\*\\GPUCache",
                "%LOCALAPPDATA%\\Vivaldi\\User Data\\*\\Service Worker\\CacheStorage",
                "%LOCALAPPDATA%\\Vivaldi\\User Data\\*\\Service Worker\\ScriptCache",
                "%LOCALAPPDATA%\\Vivaldi\\User Data\\GrShaderCache",
                "%LOCALAPPDATA%\\Vivaldi\\User Data\\ShaderCache",
            ],
        },
        ProtectSpec {
            root: "%LOCALAPPDATA%\\Opera Software",
            allow: &[
                "%LOCALAPPDATA%\\Opera Software\\Opera *\\Cache",
                "%LOCALAPPDATA%\\Opera Software\\Opera *\\Code Cache",
                "%LOCALAPPDATA%\\Opera Software\\Opera *\\GPUCache",
                "%LOCALAPPDATA%\\Opera Software\\Opera *\\Service Worker\\CacheStorage",
                "%LOCALAPPDATA%\\Opera Software\\Opera *\\Service Worker\\ScriptCache",
                "%LOCALAPPDATA%\\Opera Software\\Opera *\\GrShaderCache",
                "%LOCALAPPDATA%\\Opera Software\\Opera *\\ShaderCache",
            ],
        },
        ProtectSpec {
            root: "%LOCALAPPDATA%\\JetBrains",
            allow: &[
                "%LOCALAPPDATA%\\JetBrains\\*\\caches",
                "%LOCALAPPDATA%\\JetBrains\\*\\index",
                "%LOCALAPPDATA%\\JetBrains\\*\\jcef_cache",
                "%LOCALAPPDATA%\\JetBrains\\*\\log",
                "%LOCALAPPDATA%\\JetBrains\\*\\full-line",
            ],
        },
        ProtectSpec {
            root: "%LOCALAPPDATA%\\Microsoft\\Windows",
            allow: &[],
        },
        ProtectSpec {
            root: "C:\\Users\\Public",
            allow: &[],
        },
        ProtectSpec {
            root: "C:\\ProgramData\\LGHUB",
            allow: &["C:\\ProgramData\\LGHUB\\cache"],
        },
        ProtectSpec {
            root: "C:\\ProgramData\\Timi Personal Computing",
            allow: &["C:\\ProgramData\\Timi Personal Computing\\Update"],
        },
        ProtectSpec {
            root: "C:\\ProgramData\\Adobe",
            allow: &[],
        },
        ProtectSpec {
            root: "C:\\ProgramData\\Microsoft",
            allow: &[],
        },
        ProtectSpec {
            root: "C:\\ProgramData\\Package Cache",
            allow: &[],
        },
        ProtectSpec {
            root: "C:\\ProgramData\\MySQL",
            allow: &[],
        },
        ProtectSpec {
            root: "C:\\Windows",
            allow: &[
                "C:\\Windows\\Temp",
                "%SystemRoot%\\ServiceProfiles\\NetworkService\\AppData\\Local\\Microsoft\\Windows\\DeliveryOptimization\\Cache",
            ],
        },
        ProtectSpec {
            root: "C:\\Program Files",
            allow: &[],
        },
        ProtectSpec {
            root: "C:\\Program Files (x86)",
            allow: &[],
        },
        ProtectSpec {
            root: "%LOCALAPPDATA%\\Microsoft\\Edge\\User Data",
            allow: &[
                "%LOCALAPPDATA%\\Microsoft\\Edge\\User Data\\Default\\Service Worker\\CacheStorage",
                "%LOCALAPPDATA%\\Microsoft\\Edge\\User Data\\Default\\Service Worker\\ScriptCache",
                "%LOCALAPPDATA%\\Microsoft\\Edge\\User Data\\Default\\Code Cache",
                "%LOCALAPPDATA%\\Microsoft\\Edge\\User Data\\Default\\Cache",
            ],
        },
        ProtectSpec {
            root: "%LOCALAPPDATA%\\Mozilla\\Firefox\\Profiles",
            allow: &["%LOCALAPPDATA%\\Mozilla\\Firefox\\Profiles\\*\\cache2"],
        },
        ProtectSpec {
            root: "%USERPROFILE%\\Documents",
            allow: &[],
        },
        ProtectSpec {
            root: "%USERPROFILE%\\Desktop",
            allow: &[],
        },
        ProtectSpec {
            root: "%USERPROFILE%\\Pictures",
            allow: &[],
        },
        ProtectSpec {
            root: "%USERPROFILE%\\Videos",
            allow: &[],
        },
        ProtectSpec {
            root: "%USERPROFILE%\\Music",
            allow: &[],
        },
        ProtectSpec {
            root: "%USERPROFILE%\\OneDrive",
            allow: &[],
        },
        ProtectSpec {
            root: "%USERPROFILE%\\Downloads",
            allow: &[],
        },
        ProtectSpec {
            root: "%USERPROFILE%\\.dsh",
            allow: &[],
        },
        ProtectSpec {
            root: "%USERPROFILE%\\.vscode",
            allow: &[],
        },
        ProtectSpec {
            root: "%USERPROFILE%\\.codex",
            allow: &[],
        },
        ProtectSpec {
            root: "%USERPROFILE%\\.workbuddy",
            allow: &[],
        },
        ProtectSpec {
            root: "%USERPROFILE%\\.rustup",
            allow: &[],
        },
        ProtectSpec {
            root: "%USERPROFILE%\\.cargo",
            allow: &[
                "%USERPROFILE%\\.cargo\\registry\\cache",
                "%USERPROFILE%\\.cargo\\registry\\src",
            ],
        },
        ProtectSpec {
            root: "%USERPROFILE%\\.m2",
            allow: &[],
        },
        ProtectSpec {
            root: "%USERPROFILE%\\.gradle",
            allow: &[],
        },
    ]
}

/// True when a protected path (or protected root) exists inside this path.
/// Used to flag candidates that would otherwise swallow user/system data.
pub fn contains_protected(path: &Path) -> bool {
    let raw = path.to_string_lossy().replace('/', "\\");
    let s = trim_trailing_sep(&long_path_for_protection(&raw));
    for spec in protect_specs() {
        if let Ok(root) = expand_env(spec.root) {
            let root = trim_trailing_sep(&long_path_for_protection(&root));
            if is_under_str(&root, &s) {
                return true;
            }
        }
    }
    false
}

/// Returns Some(reason) when the path is protected and must not be removed.
pub fn is_protected(path: &Path) -> Option<String> {
    let raw = normalize_slashes(&path.to_string_lossy());
    if raw.is_empty() {
        return Some("空路径".into());
    }
    // Only plain drive-letter paths are accepted. This blocks UNC, device
    // (`\\?\`, `\\.\`) and relative paths from bypassing the protection table.
    let b = raw.as_bytes();
    if b.len() < 3 || !b[0].is_ascii_alphabetic() || b[1] != b':' || b[2] != b'\\' {
        return Some("不支持的路径形式（仅允许盘符绝对路径）".into());
    }
    for seg in raw[3..].split('\\') {
        if seg.is_empty() {
            continue;
        }
        if seg == "." || seg == ".." || seg.ends_with('.') || seg.ends_with(' ') {
            return Some("路径包含 .、.. 或以点/空格结尾的路径段".into());
        }
    }
    let s = trim_trailing_sep(&long_path_for_protection(&raw));
    if Path::new(&s).parent().is_none() {
        return Some("磁盘根目录受保护".into());
    }
    // Exact root directories are never deletable themselves.
    for exact in [
        "%USERPROFILE%",
        "%LOCALAPPDATA%",
        "%APPDATA%",
        "%PROGRAMDATA%",
        "%SystemRoot%",
        "C:\\Users",
    ] {
        if let Ok(e) = expand_env(exact) {
            if s.eq_ignore_ascii_case(&trim_trailing_sep(&long_path_for_protection(&e))) {
                return Some(format!("根目录受保护: {exact}"));
            }
        }
    }
    for spec in protect_specs() {
        let root = match expand_env(spec.root) {
            Ok(v) => trim_trailing_sep(&long_path_for_protection(&v)),
            Err(_) => continue,
        };
        if !is_under_str(&s, &root) {
            continue;
        }
        if path_allowed(&s, spec.allow) {
            continue;
        }
        return Some(format!("受保护路径: {}", spec.root));
    }
    None
}

pub fn inspect_path(path: &Path) -> Inspect {
    let mut out = Inspect::default();
    inspect_inner(path, &mut out);
    out
}

fn inspect_inner(path: &Path, out: &mut Inspect) {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(_) => {
            out.errors += 1;
            return;
        }
    };
    if is_reparse(&meta) {
        return;
    }
    if let Ok(t) = meta.modified() {
        out.newest = Some(match out.newest {
            Some(cur) if cur >= t => cur,
            _ => t,
        });
    }
    if meta.is_dir() {
        match fs::read_dir(path) {
            Ok(rd) => {
                for e in rd {
                    match e {
                        Ok(e) => inspect_inner(&e.path(), out),
                        Err(_) => out.errors += 1,
                    }
                }
            }
            Err(_) => out.errors += 1,
        }
    } else if meta.is_file() {
        out.bytes += meta.len();
        out.files += 1;
    }
}

pub fn is_old_enough(newest: Option<SystemTime>, min_age_days: u64) -> bool {
    if min_age_days == 0 {
        return true;
    }
    let Some(ts) = newest else {
        return true;
    };
    match SystemTime::now().duration_since(ts) {
        Ok(d) => d >= Duration::from_secs(min_age_days * 86_400),
        Err(_) => false,
    }
}

pub fn delete_entry(path: &Path, stats: &mut DelStats) {
    if let Some(reason) = is_protected(path) {
        stats.skipped_protected += 1;
        stats.error(format!("{}: {reason}", path.display()));
        return;
    }
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) => {
            stats.error(format!("{}: {e}", path.display()));
            return;
        }
    };
    if is_reparse(&meta) {
        let res = if meta.is_dir() {
            fs::remove_dir(path)
        } else {
            fs::remove_file(path)
        };
        match res {
            Ok(()) => {
                stats.deleted_files += 1;
            }
            Err(e) => stats.error(format!("{}: {e}", path.display())),
        }
        return;
    }
    if meta.is_dir() {
        match fs::read_dir(path) {
            Ok(rd) => {
                for e in rd {
                    match e {
                        Ok(e) => delete_entry(&e.path(), stats),
                        Err(e) => stats.error(format!("{}: {e}", path.display())),
                    }
                }
            }
            Err(e) => stats.error(format!("{}: {e}", path.display())),
        }
        match fs::remove_dir(path) {
            Ok(()) => {}
            Err(_) => {
                // Locked/unremoved children were already reported; an empty
                // directory that still cannot be removed is an error.
                if !fs::read_dir(path).map(|mut d| d.next().is_some()).unwrap_or(false) {
                    stats.error(format!("无法删除目录: {}", path.display()));
                }
            }
        }
    } else {
        let len = meta.len();
        match fs::remove_file(path) {
            Ok(()) => {
                stats.freed_bytes += len;
                stats.deleted_files += 1;
            }
            Err(e) => {
                stats.skipped_files += 1;
                stats.error(format!("{}: {e}", path.display()));
            }
        }
    }
}

/// Delete a rule target according to its mode, respecting `min_age_days`.
pub fn delete_for_mode(
    target: &Path,
    mode: RuleMode,
    min_age_days: u64,
    stats: &mut DelStats,
    skipped_recent: &mut u64,
) {
    let meta0 = match fs::symlink_metadata(target) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
        Err(e) => {
            stats.error(format!("{}: {e}", target.display()));
            return;
        }
    };
    if is_reparse(&meta0) {
        return;
    }
    match mode {
        RuleMode::Dir => {
            if min_age_days > 0 {
                let info = inspect_path(target);
                if !is_old_enough(info.newest, min_age_days) {
                    *skipped_recent += info.bytes;
                    return;
                }
            }
            delete_entry(target, stats);
        }
        RuleMode::Contents => {
            if !meta0.is_dir() {
                stats.error(format!("目标不是目录: {}", target.display()));
                return;
            }
            match fs::read_dir(target) {
                Ok(rd) => {
                    for e in rd {
                        let Ok(e) = e else { continue };
                        let child = e.path();
                        if min_age_days > 0 {
                            let info = inspect_path(&child);
                            if !is_old_enough(info.newest, min_age_days) {
                                *skipped_recent += info.bytes;
                                continue;
                            }
                        }
                        delete_entry(&child, stats);
                    }
                }
                Err(e) => stats.error(format!("{}: {e}", target.display())),
            }
        }
        RuleMode::Files => {
            if !meta0.is_file() {
                stats.error(format!("目标不是文件: {}", target.display()));
                return;
            }
            if min_age_days > 0 {
                let info = inspect_path(target);
                if !is_old_enough(info.newest, min_age_days) {
                    *skipped_recent += info.bytes;
                    return;
                }
            }
            delete_entry(target, stats);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcard_basics() {
        assert!(wildcard_match("my-app-updater", "*-updater"));
        assert!(wildcard_match(".claude-code-abc", ".claude-code-*"));
        assert!(!wildcard_match("npm-cache", "*-updater"));
        assert!(wildcard_match("cache2", "cache?"));
    }

    #[test]
    fn env_and_pattern() {
        let expanded = expand_env("%SystemRoot%\\Temp").unwrap();
        assert!(expanded.to_ascii_lowercase().ends_with("\\temp"));
        assert!(match_path_pattern(
            "C:\\Windows\\Temp\\foo.txt",
            "C:\\Windows\\Temp\\*"
        ));
        assert!(!match_path_pattern(
            "C:\\Windows\\System32\\foo.dll",
            "C:\\Windows\\Temp\\*"
        ));
    }

    #[test]
    fn protection() {
        assert!(is_protected(Path::new("C:\\Windows\\System32\\x.dll")).is_some());
        assert!(is_protected(Path::new("C:\\Windows\\Temp\\foo.tmp")).is_none());
        assert!(is_protected(Path::new("C:\\Windows\\WinSxS\\x")).is_some());
        let appdata = std::env::var("APPDATA").unwrap();
        let p = PathBuf::from(&appdata)
            .join("npm")
            .join("node_modules")
            .join("@anthropic-ai")
            .join(".claude-code-abc");
        assert!(is_protected(&p).is_none());
        let q = PathBuf::from(&appdata).join("npm").join("node_modules").join("claude-code");
        assert!(is_protected(&q).is_some());
    }

    #[test]
    fn protection_new_cache_allowlists() {
        let local = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap());
        let roaming = PathBuf::from(std::env::var("APPDATA").unwrap());
        let user = PathBuf::from(std::env::var("USERPROFILE").unwrap());

        let chrome_cache = local
            .join("Google")
            .join("Chrome")
            .join("User Data")
            .join("Default")
            .join("Cache");
        assert!(is_protected(&chrome_cache).is_none());
        let chrome_login = local
            .join("Google")
            .join("Chrome")
            .join("User Data")
            .join("Default")
            .join("Login Data");
        assert!(is_protected(&chrome_login).is_some());

        let wechat_cache = roaming
            .join("Tencent")
            .join("xwechat")
            .join("radium")
            .join("web")
            .join("profiles")
            .join("multitab")
            .join("Cache");
        assert!(is_protected(&wechat_cache).is_none());
        assert!(
            is_protected(&roaming.join("Tencent").join("xwechat").join("users")).is_some()
        );

        let code_cache = roaming.join("Code").join("CachedData");
        assert!(is_protected(&code_cache).is_none());
        assert!(
            is_protected(&roaming.join("Code").join("User").join("settings.json")).is_some()
        );

        let jetbrains_cache = local
            .join("JetBrains")
            .join("IntelliJIdea2026.1")
            .join("caches");
        assert!(is_protected(&jetbrains_cache).is_none());
        assert!(
            is_protected(
                &local
                    .join("JetBrains")
                    .join("IntelliJIdea2026.1")
                    .join("LocalHistory")
            )
            .is_some()
        );

        let cargo_cache = user
            .join(".cargo")
            .join("registry")
            .join("cache");
        assert!(is_protected(&cargo_cache).is_none());
        assert!(is_protected(&user.join(".cargo").join("config.toml")).is_some());

        let discord_cache = roaming.join("discord").join("Cache");
        assert!(is_protected(&discord_cache).is_none());
        assert!(
            is_protected(&roaming.join("discord").join("Local Storage")).is_some()
        );

        let delivery_cache = Path::new(
            "C:\\Windows\\ServiceProfiles\\NetworkService\\AppData\\Local\\Microsoft\\Windows\\DeliveryOptimization\\Cache",
        );
        assert!(is_protected(delivery_cache).is_none());
        assert!(is_protected(Path::new("C:\\Windows\\System32\\x.dll")).is_some());
    }

    #[test]
    fn rejects_path_aliases() {
        for p in [
            "C:\\Windows\\Temp\\..\\System32",
            "C:\\Windows.\\System32",
            "\\\\?\\C:\\Windows\\System32",
            "\\\\.\\C:\\Windows\\System32",
            "\\\\localhost\\C$\\Windows\\System32",
            "relative\\path",
        ] {
            assert!(is_protected(Path::new(p)).is_some(), "should reject {p}");
        }
        for p in [
            "C:\\Windows\\Temp\\..\\System32",
            "C:\\Windows.\\System32",
            "\\\\?\\C:\\Windows\\System32",
            "C:\\",
            "relative\\path",
        ] {
            assert!(normalize_rule_pattern(p).is_err(), "should reject pattern {p}");
        }
    }

    #[test]
    fn protects_user_and_known_profiles() {
        assert!(is_protected(Path::new("C:\\Users")).is_some());
        assert!(is_protected(Path::new("C:\\Users\\Public\\x")).is_some());
        let profile = std::env::var("USERPROFILE").unwrap();
        let projects = PathBuf::from(&profile).join("Projects").join("x");
        assert!(is_protected(&projects).is_some());
        let local = std::env::var("LOCALAPPDATA").unwrap();
        let chrome = PathBuf::from(&local)
            .join("Google")
            .join("Chrome")
            .join("User Data")
            .join("Default")
            .join("History");
        assert!(is_protected(&chrome).is_some());
        let packages = PathBuf::from(&local).join("Packages").join("x");
        assert!(is_protected(&packages).is_some());
        let npm_cache = PathBuf::from(&local).join("npm-cache");
        assert!(is_protected(&npm_cache).is_none());
        let temp = PathBuf::from(&local).join("Temp").join("x.tmp");
        assert!(is_protected(&temp).is_none());
    }

    #[test]
    fn files_mode_never_deletes_directory() {
        let base = std::env::temp_dir().join(format!(
            "diskclean-files-mode-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let dir_target = base.join("trap.xlog");
        fs::create_dir_all(&dir_target).unwrap();
        fs::write(dir_target.join("inner.txt"), "keep").unwrap();
        let mut stats = DelStats::default();
        let mut recent = 0;
        delete_for_mode(&dir_target, RuleMode::Files, 0, &mut stats, &mut recent);
        assert!(dir_target.exists());
        assert!(dir_target.join("inner.txt").exists());
        assert!(!stats.errors.is_empty());
        let _ = fs::remove_dir_all(&base);
    }
}
