use crate::model::{Rule, RuleFile, RuleMode};
use std::fs;
use std::path::{Path, PathBuf};

pub const RULES_HEADER: &str = "\
# DiskClean rules — editable by hand or through `diskclean-cli rules add`.
# Full schema, matching rules and safety notes: docs/RULES.md, docs/SAFETY.md.
# paths: %ENV% variables are expanded; * and ? match one path segment (case-insensitive).
# mode: dir = delete the matched entry; contents = delete inside a directory;
#       files = delete matched files (e.g. *.xlog).
# requires_admin: rule needs an elevated process.
# processes: lowercase process names without .exe; running apps block the rule.
# auto_close_background: end background-only processes before cleaning;
#                        visible windows are never closed (rule is skipped).
# min_age_days: only touch targets whose newest mtime is at least N days old (0 = off).
# enabled: default check state in the GUI; `clean --all` includes it.
";

pub fn rules_path() -> PathBuf {
    if let Ok(p) = std::env::var("DISKCLEAN_RULES") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    let dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));
    dir.join("rules.toml")
}

/// The 10 rules recorded from the manual cleanup session.
pub fn default_rules() -> Vec<Rule> {
    let s = |v: &str| v.to_string();
    let paths = |v: &[&str]| v.iter().map(|p| p.to_string()).collect::<Vec<_>>();
    vec![
        Rule {
            id: s("npm-cache"),
            name: s("npm 缓存"),
            description: s("npm 下载缓存与 npx 缓存；清理后下次 npm install 会按需重新下载，不影响已安装的包。"),
            category: s("package-manager"),
            mode: RuleMode::Dir,
            paths: paths(&["%LOCALAPPDATA%\\npm-cache", "%USERPROFILE%\\.npm"]),
            requires_admin: false,
            processes: vec![],
            auto_close_background: false,
            min_age_days: 0,
            enabled: true,
        },
        Rule {
            id: s("electron-updater"),
            name: s("Electron 更新器安装包缓存"),
            description: s("各 Electron 应用下载的更新安装包（installer.exe / pending / blockmap）；下次更新时会重新下载。"),
            category: s("updater"),
            mode: RuleMode::Dir,
            paths: paths(&["%LOCALAPPDATA%\\*-updater"]),
            requires_admin: false,
            processes: vec![],
            auto_close_background: false,
            min_age_days: 0,
            enabled: true,
        },
        Rule {
            id: s("install-staging"),
            name: s("安装更新残留"),
            description: s("安装或更新中断留下的暂存目录（仅清理超过 1 天的残留，避免误删正在进行的安装）。"),
            category: s("staging"),
            mode: RuleMode::Dir,
            paths: paths(&[
                "%LOCALAPPDATA%\\Programs\\.@*-aidesktop.ready-*",
                "%APPDATA%\\npm\\node_modules\\@anthropic-ai\\.claude-code-*",
            ]),
            requires_admin: false,
            processes: vec![],
            auto_close_background: false,
            min_age_days: 1,
            enabled: true,
        },
        Rule {
            id: s("edge-cache"),
            name: s("Edge 浏览器缓存"),
            description: s("Service Worker / 代码 / HTTP 缓存。Edge 有窗口时跳过；只有后台进程时会自动结束后清理。"),
            category: s("browser"),
            mode: RuleMode::Dir,
            paths: paths(&[
                "%LOCALAPPDATA%\\Microsoft\\Edge\\User Data\\Default\\Service Worker\\CacheStorage",
                "%LOCALAPPDATA%\\Microsoft\\Edge\\User Data\\Default\\Service Worker\\ScriptCache",
                "%LOCALAPPDATA%\\Microsoft\\Edge\\User Data\\Default\\Code Cache",
                "%LOCALAPPDATA%\\Microsoft\\Edge\\User Data\\Default\\Cache",
            ]),
            requires_admin: false,
            processes: vec![s("msedge")],
            auto_close_background: true,
            min_age_days: 0,
            enabled: true,
        },
        Rule {
            id: s("firefox-cache"),
            name: s("Firefox 浏览器缓存"),
            description: s("各 Firefox 配置目录的 cache2。Firefox 有窗口时跳过；只有后台进程时会自动结束后清理。"),
            category: s("browser"),
            mode: RuleMode::Dir,
            paths: paths(&["%LOCALAPPDATA%\\Mozilla\\Firefox\\Profiles\\*\\cache2"]),
            requires_admin: false,
            processes: vec![s("firefox")],
            auto_close_background: true,
            min_age_days: 0,
            enabled: true,
        },
        Rule {
            id: s("playwright"),
            name: s("Playwright 浏览器内核"),
            description: s("Playwright 下载的 Chromium 等内核；删除后需要时执行 npx playwright install 重新下载。"),
            category: s("dev-tool"),
            mode: RuleMode::Dir,
            paths: paths(&["%LOCALAPPDATA%\\ms-playwright"]),
            requires_admin: false,
            processes: vec![],
            auto_close_background: false,
            min_age_days: 0,
            enabled: true,
        },
        Rule {
            id: s("temp"),
            name: s("临时文件"),
            description: s("用户和 Windows 临时目录的内容；正在占用的文件自动跳过。"),
            category: s("temp"),
            mode: RuleMode::Contents,
            paths: paths(&["%LOCALAPPDATA%\\Temp", "C:\\Windows\\Temp"]),
            requires_admin: false,
            processes: vec![],
            auto_close_background: false,
            min_age_days: 0,
            enabled: true,
        },
        Rule {
            id: s("wechat-logs"),
            name: s("微信旧日志"),
            description: s("只删除微信日志目录下的 .xlog 文件，正在写入的文件自动跳过；不会关闭微信，也不会碰聊天记录。"),
            category: s("logs"),
            mode: RuleMode::Files,
            paths: paths(&["%APPDATA%\\Tencent\\xwechat\\log\\*.xlog"]),
            requires_admin: false,
            processes: vec![],
            auto_close_background: false,
            min_age_days: 0,
            enabled: true,
        },
        Rule {
            id: s("wps-addons"),
            name: s("WPS 插件缓存"),
            description: s("WPS 插件池与插件数据；WPS 会在下次启动时自动重新下载。有窗口时跳过，只有后台进程时自动结束。"),
            category: s("office"),
            mode: RuleMode::Dir,
            paths: paths(&[
                "%APPDATA%\\kingsoft\\wps\\addons\\pool",
                "%APPDATA%\\kingsoft\\wps\\addons\\data",
            ]),
            requires_admin: false,
            processes: vec![
                s("wps"),
                s("wpscloudsvr"),
                s("wpscenter"),
                s("et"),
                s("wpp"),
                s("wpspdf"),
                s("ksolaunch"),
            ],
            auto_close_background: true,
            min_age_days: 0,
            enabled: true,
        },
        Rule {
            id: s("programdata"),
            name: s("G HUB 缓存与小米电脑管家旧更新包"),
            description: s("罗技 G HUB 下载缓存和 Timi（小米电脑管家）旧更新安装包；需要管理员权限。"),
            category: s("programdata"),
            mode: RuleMode::Contents,
            paths: paths(&[
                "C:\\ProgramData\\LGHUB\\cache",
                "C:\\ProgramData\\Timi Personal Computing\\Update",
            ]),
            requires_admin: true,
            processes: vec![s("lghub"), s("lghub_updater")],
            auto_close_background: true,
            min_age_days: 0,
            enabled: true,
        },
    ]
}

fn load_rules_existing_impl(path: &Path) -> Result<RuleFile, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("读取规则文件 {} 失败: {e}", path.display()))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let rf: RuleFile = toml::from_str(text).map_err(|e| format!("解析规则文件 {} 失败: {e}", path.display()))?;
    validate_rule_file(&rf)?;
    Ok(rf)
}

/// Load rules without creating a file (for read-only commands).
pub fn load_rules_existing(path: &Path) -> Result<RuleFile, String> {
    if !path.exists() {
        return Err(format!("规则文件不存在: {}", path.display()));
    }
    load_rules_existing_impl(path)
}

/// Load rules, creating the default rules file when it does not exist yet.
pub fn load_rules(path: &Path) -> Result<RuleFile, String> {
    if path.exists() {
        load_rules_existing_impl(path)
    } else {
        let rf = RuleFile::new(default_rules());
        save_rules(path, &rf)?;
        Ok(rf)
    }
}

pub fn save_rules(path: &Path, rf: &RuleFile) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("无法创建目录 {}: {e}", parent.display()))?;
        }
    }
    let body = toml::to_string_pretty(rf).map_err(|e| format!("序列化规则失败: {e}"))?;
    let tmp = path.with_extension("toml.tmp");
    fs::write(&tmp, format!("{RULES_HEADER}{body}")).map_err(|e| format!("写入规则失败: {e}"))?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("替换规则文件失败: {e}")
    })
}

pub fn validate_rule(rule: &Rule) -> Result<(), String> {
    if rule.id.is_empty() {
        return Err("规则 id 不能为空".into());
    }
    if !rule
        .id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
    {
        return Err(format!("规则 id 只能包含 ASCII 字母、数字、- _ .：{}", rule.id));
    }
    if rule.name.trim().is_empty() {
        return Err(format!("规则 {} 缺少 name", rule.id));
    }
    if rule.paths.is_empty() {
        return Err(format!("规则 {} 至少需要一个路径", rule.id));
    }
    if rule.paths.iter().any(|p| p.trim().is_empty()) {
        return Err(format!("规则 {} 含有空路径", rule.id));
    }
    for p in &rule.paths {
        let (normalized, _) = crate::fsutil::normalize_rule_pattern(p)
            .map_err(|e| format!("规则 {} 路径无效: {e}", rule.id))?;
        if let Some(reason) =
            crate::fsutil::is_protected(std::path::Path::new(&normalized))
        {
            return Err(format!("规则 {} 指向受保护路径（{reason}）: {p}", rule.id));
        }
    }
    for p in &rule.processes {
        if p.trim().is_empty() {
            return Err(format!("规则 {} 含有空进程名", rule.id));
        }
    }
    Ok(())
}

pub fn validate_rule_file(rf: &RuleFile) -> Result<(), String> {
    let mut seen = std::collections::HashSet::new();
    for rule in &rf.rules {
        validate_rule(rule)?;
        if !seen.insert(rule.id.to_ascii_lowercase()) {
            return Err(format!("规则 id 重复: {}", rule.id));
        }
    }
    Ok(())
}

/// Upsert a rule; returns true when an existing rule was replaced.
pub fn upsert_rule(rf: &mut RuleFile, rule: Rule, replace: bool) -> Result<bool, String> {
    validate_rule(&rule)?;
    if let Some(existing) = rf
        .rules
        .iter_mut()
        .find(|r| r.id.eq_ignore_ascii_case(&rule.id))
    {
        if !replace {
            return Err(format!("规则 {} 已存在（使用 --replace 覆盖）", rule.id));
        }
        *existing = rule;
        Ok(true)
    } else {
        rf.rules.push(rule);
        Ok(false)
    }
}
