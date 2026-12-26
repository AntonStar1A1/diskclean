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
# risk / rebuild_note / tested_app_version / last_verified: informational metadata.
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

/// The 10 built-in rules. `enabled` controls the default check state and
/// `clean --all` inclusion; the safe subset (npm, temp, Edge, Firefox) is on
/// by default, while larger/optional caches require an explicit opt-in.
pub fn default_rules() -> Vec<Rule> {
    let s = |v: &str| v.to_string();
    let paths = |v: &[&str]| v.iter().map(|p| p.to_string()).collect::<Vec<_>>();
    let verified = || s("2026-12-26");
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
            risk: s("low"),
            rebuild_note: s("下次 npm install/npx 会重新下载所需包"),
            tested_app_version: s("npm"),
            last_verified: verified(),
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
            min_age_days: 1,
            enabled: false,
            risk: s("medium"),
            rebuild_note: s("应用下次更新时会重新下载安装包"),
            tested_app_version: s("electron-updater"),
            last_verified: verified(),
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
            enabled: false,
            risk: s("medium"),
            rebuild_note: s("可能重新触发安装/更新下载"),
            tested_app_version: s("claude-code/opencode"),
            last_verified: verified(),
        },
        Rule {
            id: s("edge-cache"),
            name: s("Edge 浏览器缓存"),
            description: s("Service Worker / 代码 / HTTP 缓存。Edge 有窗口时跳过；只有后台进程时可按选项结束后清理。"),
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
            risk: s("low"),
            rebuild_note: s("页面首次加载可能略慢，缓存自动重建"),
            tested_app_version: s("Edge 159"),
            last_verified: verified(),
        },
        Rule {
            id: s("firefox-cache"),
            name: s("Firefox 浏览器缓存"),
            description: s("各 Firefox 配置目录的 cache2。Firefox 有窗口时跳过；只有后台进程时可按选项结束后清理。"),
            category: s("browser"),
            mode: RuleMode::Dir,
            paths: paths(&["%LOCALAPPDATA%\\Mozilla\\Firefox\\Profiles\\*\\cache2"]),
            requires_admin: false,
            processes: vec![s("firefox")],
            auto_close_background: true,
            min_age_days: 0,
            enabled: true,
            risk: s("low"),
            rebuild_note: s("页面首次加载可能略慢，缓存自动重建"),
            tested_app_version: s("Firefox"),
            last_verified: verified(),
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
            enabled: false,
            risk: s("high"),
            rebuild_note: s("需重新执行 npx playwright install，可能需要代理下载数百 MB"),
            tested_app_version: s("Playwright"),
            last_verified: verified(),
        },
        Rule {
            id: s("temp"),
            name: s("临时文件"),
            description: s("用户和 Windows 临时目录的内容（仅 1 天前）；正在占用的文件自动跳过。"),
            category: s("temp"),
            mode: RuleMode::Contents,
            paths: paths(&["%LOCALAPPDATA%\\Temp", "C:\\Windows\\Temp"]),
            requires_admin: false,
            processes: vec![],
            auto_close_background: false,
            min_age_days: 1,
            enabled: true,
            risk: s("low"),
            rebuild_note: s("临时文件由应用按需重建；1 天内的新文件会被跳过"),
            tested_app_version: s("Windows 11"),
            last_verified: verified(),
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
            enabled: false,
            risk: s("low"),
            rebuild_note: s("日志会继续产生；不影响聊天记录"),
            tested_app_version: s("WeChat 4.x"),
            last_verified: verified(),
        },
        Rule {
            id: s("wps-addons"),
            name: s("WPS 插件缓存"),
            description: s("WPS 插件池与插件数据；WPS 会在下次启动时自动重新下载。有窗口时跳过，只有后台进程时可按选项结束。"),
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
            enabled: false,
            risk: s("medium"),
            rebuild_note: s("下次启动 WPS 会重新下载插件"),
            tested_app_version: s("WPS"),
            last_verified: verified(),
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
            enabled: false,
            risk: s("medium"),
            rebuild_note: s("G HUB 会按需重建缓存；小米电脑管家可能需要重新检查更新"),
            tested_app_version: s("LGHUB/Timi"),
            last_verified: verified(),
        },
        Rule {
            id: s("chrome-cache"),
            name: s("Google Chrome 浏览器缓存"),
            description: s("Chrome 各 Profile 的 Cache、Code Cache、GPUCache、Service Worker 缓存和着色器缓存；不影响书签、密码、扩展和登录状态。"),
            category: s("browser"),
            mode: RuleMode::Dir,
            paths: paths(&[
                "%LOCALAPPDATA%\\Google\\Chrome\\User Data\\*\\Cache",
                "%LOCALAPPDATA%\\Google\\Chrome\\User Data\\*\\Code Cache",
                "%LOCALAPPDATA%\\Google\\Chrome\\User Data\\*\\GPUCache",
                "%LOCALAPPDATA%\\Google\\Chrome\\User Data\\*\\Service Worker\\CacheStorage",
                "%LOCALAPPDATA%\\Google\\Chrome\\User Data\\*\\Service Worker\\ScriptCache",
                "%LOCALAPPDATA%\\Google\\Chrome\\User Data\\GrShaderCache",
                "%LOCALAPPDATA%\\Google\\Chrome\\User Data\\ShaderCache",
            ]),
            requires_admin: false,
            processes: vec![s("chrome")],
            auto_close_background: true,
            min_age_days: 0,
            enabled: false,
            risk: s("low"),
            rebuild_note: s("首次访问网站会重新下载缓存；不影响书签、密码、扩展和登录状态"),
            tested_app_version: s(""),
            last_verified: s(""),
        },
        Rule {
            id: s("brave-cache"),
            name: s("Brave 浏览器缓存"),
            description: s("Brave 各 Profile 的 HTTP 缓存、Code Cache、GPUCache、Service Worker 缓存和着色器缓存；不影响书签、密码、扩展和登录状态。"),
            category: s("browser"),
            mode: RuleMode::Dir,
            paths: paths(&[
                "%LOCALAPPDATA%\\BraveSoftware\\Brave-Browser\\User Data\\*\\Cache",
                "%LOCALAPPDATA%\\BraveSoftware\\Brave-Browser\\User Data\\*\\Code Cache",
                "%LOCALAPPDATA%\\BraveSoftware\\Brave-Browser\\User Data\\*\\GPUCache",
                "%LOCALAPPDATA%\\BraveSoftware\\Brave-Browser\\User Data\\*\\Service Worker\\CacheStorage",
                "%LOCALAPPDATA%\\BraveSoftware\\Brave-Browser\\User Data\\*\\Service Worker\\ScriptCache",
                "%LOCALAPPDATA%\\BraveSoftware\\Brave-Browser\\User Data\\GrShaderCache",
                "%LOCALAPPDATA%\\BraveSoftware\\Brave-Browser\\User Data\\ShaderCache",
            ]),
            requires_admin: false,
            processes: vec![s("brave")],
            auto_close_background: true,
            min_age_days: 0,
            enabled: false,
            risk: s("low"),
            rebuild_note: s("首次访问网站会重新下载缓存；不影响书签、密码、扩展和登录状态"),
            tested_app_version: s(""),
            last_verified: s(""),
        },
        Rule {
            id: s("vivaldi-cache"),
            name: s("Vivaldi 浏览器缓存"),
            description: s("Vivaldi 各 Profile 的 HTTP 缓存、Code Cache、GPUCache、Service Worker 缓存和着色器缓存；不影响书签、密码、扩展和登录状态。"),
            category: s("browser"),
            mode: RuleMode::Dir,
            paths: paths(&[
                "%LOCALAPPDATA%\\Vivaldi\\User Data\\*\\Cache",
                "%LOCALAPPDATA%\\Vivaldi\\User Data\\*\\Code Cache",
                "%LOCALAPPDATA%\\Vivaldi\\User Data\\*\\GPUCache",
                "%LOCALAPPDATA%\\Vivaldi\\User Data\\*\\Service Worker\\CacheStorage",
                "%LOCALAPPDATA%\\Vivaldi\\User Data\\*\\Service Worker\\ScriptCache",
                "%LOCALAPPDATA%\\Vivaldi\\User Data\\GrShaderCache",
                "%LOCALAPPDATA%\\Vivaldi\\User Data\\ShaderCache",
            ]),
            requires_admin: false,
            processes: vec![s("vivaldi")],
            auto_close_background: true,
            min_age_days: 0,
            enabled: false,
            risk: s("low"),
            rebuild_note: s("首次访问网站会重新下载缓存；不影响书签、密码、扩展和登录状态"),
            tested_app_version: s(""),
            last_verified: s(""),
        },
        Rule {
            id: s("opera-cache"),
            name: s("Opera 浏览器缓存"),
            description: s("Opera Stable / GX 的 HTTP 缓存、Code Cache、GPUCache、Service Worker 缓存和着色器缓存；不影响书签、密码、扩展和登录状态。"),
            category: s("browser"),
            mode: RuleMode::Dir,
            paths: paths(&[
                "%LOCALAPPDATA%\\Opera Software\\Opera *\\Cache",
                "%LOCALAPPDATA%\\Opera Software\\Opera *\\Code Cache",
                "%LOCALAPPDATA%\\Opera Software\\Opera *\\GPUCache",
                "%LOCALAPPDATA%\\Opera Software\\Opera *\\Service Worker\\CacheStorage",
                "%LOCALAPPDATA%\\Opera Software\\Opera *\\Service Worker\\ScriptCache",
                "%LOCALAPPDATA%\\Opera Software\\Opera *\\GrShaderCache",
                "%LOCALAPPDATA%\\Opera Software\\Opera *\\ShaderCache",
            ]),
            requires_admin: false,
            processes: vec![s("opera")],
            auto_close_background: true,
            min_age_days: 0,
            enabled: false,
            risk: s("low"),
            rebuild_note: s("首次访问网站会重新下载缓存；不影响书签、密码、扩展和登录状态"),
            tested_app_version: s(""),
            last_verified: s(""),
        },
        Rule {
            id: s("discord-cache"),
            name: s("Discord 缓存"),
            description: s("Discord 的 Cache、Code Cache、GPUCache 和分区缓存；不影响聊天记录、账号或设置。"),
            category: s("app-cache"),
            mode: RuleMode::Dir,
            paths: paths(&[
                "%APPDATA%\\discord\\Cache",
                "%APPDATA%\\discord\\Code Cache",
                "%APPDATA%\\discord\\GPUCache",
                "%APPDATA%\\discord\\Service Worker\\CacheStorage",
                "%APPDATA%\\discord\\Service Worker\\ScriptCache",
                "%APPDATA%\\discord\\Partitions\\*\\Cache",
                "%APPDATA%\\discord\\Partitions\\*\\Code Cache",
                "%APPDATA%\\discord\\Partitions\\*\\GPUCache",
            ]),
            requires_admin: false,
            processes: vec![s("discord")],
            auto_close_background: true,
            min_age_days: 0,
            enabled: false,
            risk: s("low"),
            rebuild_note: s("下次启动会重新下载界面资源；不影响聊天记录、账号或设置"),
            tested_app_version: s(""),
            last_verified: s(""),
        },
        Rule {
            id: s("slack-cache"),
            name: s("Slack 缓存"),
            description: s("Slack 的 Cache、Code Cache、GPUCache、Service Worker 和分区缓存；不影响消息记录、账号或设置。"),
            category: s("app-cache"),
            mode: RuleMode::Dir,
            paths: paths(&[
                "%APPDATA%\\Slack\\Cache",
                "%APPDATA%\\Slack\\Code Cache",
                "%APPDATA%\\Slack\\GPUCache",
                "%APPDATA%\\Slack\\Service Worker\\CacheStorage",
                "%APPDATA%\\Slack\\Service Worker\\ScriptCache",
                "%APPDATA%\\Slack\\Partitions\\*\\Cache",
                "%APPDATA%\\Slack\\Partitions\\*\\Code Cache",
                "%APPDATA%\\Slack\\Partitions\\*\\GPUCache",
            ]),
            requires_admin: false,
            processes: vec![s("slack")],
            auto_close_background: true,
            min_age_days: 0,
            enabled: false,
            risk: s("low"),
            rebuild_note: s("下次启动会重新下载界面资源；不影响消息记录、账号或设置"),
            tested_app_version: s(""),
            last_verified: s(""),
        },
        Rule {
            id: s("wechat-web-cache"),
            name: s("微信内置浏览器缓存"),
            description: s("微信 4.x 内置 WebView（聊天内网页、小程序页面）的 Cache、Code Cache、GPUCache 和 Service Worker 缓存；不删除聊天记录、图片、文件或账号数据。"),
            category: s("app-cache"),
            mode: RuleMode::Dir,
            paths: paths(&[
                "%APPDATA%\\Tencent\\xwechat\\radium\\web\\profiles\\*\\Cache",
                "%APPDATA%\\Tencent\\xwechat\\radium\\web\\profiles\\*\\Code Cache",
                "%APPDATA%\\Tencent\\xwechat\\radium\\web\\profiles\\*\\GPUCache",
                "%APPDATA%\\Tencent\\xwechat\\radium\\web\\profiles\\*\\DawnGraphiteCache",
                "%APPDATA%\\Tencent\\xwechat\\radium\\web\\profiles\\*\\DawnWebGPUCache",
                "%APPDATA%\\Tencent\\xwechat\\radium\\web\\profiles\\*\\Service Worker\\CacheStorage",
                "%APPDATA%\\Tencent\\xwechat\\radium\\web\\profiles\\*\\Service Worker\\ScriptCache",
            ]),
            requires_admin: false,
            processes: vec![s("weixin"), s("wechat")],
            auto_close_background: false,
            min_age_days: 0,
            enabled: false,
            risk: s("low"),
            rebuild_note: s("首次打开小程序或网页会重新加载缓存；聊天记录、图片、文件和账号数据不受影响"),
            tested_app_version: s("WeChat 4.x"),
            last_verified: verified(),
        },
        Rule {
            id: s("vscode-cache"),
            name: s("VS Code 缓存"),
            description: s("VS Code 的 Cache、Code Cache、GPUCache、CachedData、已下载扩展 VSIX 缓存和 Service Worker 缓存；已安装扩展和用户设置不受影响。"),
            category: s("dev-tool"),
            mode: RuleMode::Dir,
            paths: paths(&[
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
            ]),
            requires_admin: false,
            processes: vec![s("code")],
            auto_close_background: false,
            min_age_days: 0,
            enabled: false,
            risk: s("low"),
            rebuild_note: s("VS Code 会重新生成缓存；已安装扩展和用户设置不受影响"),
            tested_app_version: s("VS Code"),
            last_verified: verified(),
        },
        Rule {
            id: s("jetbrains-cache"),
            name: s("JetBrains IDE 缓存"),
            description: s("IntelliJ IDEA、PyCharm、WebStorm 等 JetBrains IDE 的 caches、index、jcef_cache、log 和 full-line 缓存；不删除 LocalHistory、项目文件、插件和 IDE 配置。"),
            category: s("dev-tool"),
            mode: RuleMode::Dir,
            paths: paths(&[
                "%LOCALAPPDATA%\\JetBrains\\*\\caches",
                "%LOCALAPPDATA%\\JetBrains\\*\\index",
                "%LOCALAPPDATA%\\JetBrains\\*\\jcef_cache",
                "%LOCALAPPDATA%\\JetBrains\\*\\log",
                "%LOCALAPPDATA%\\JetBrains\\*\\full-line",
            ]),
            requires_admin: false,
            processes: vec![
                s("idea64"),
                s("pycharm64"),
                s("webstorm64"),
                s("clion64"),
                s("goland64"),
                s("rider64"),
                s("phpstorm64"),
                s("datagrip64"),
                s("studio64"),
            ],
            auto_close_background: false,
            min_age_days: 0,
            enabled: false,
            risk: s("medium"),
            rebuild_note: s("下次打开项目会重新建立索引，可能需要几分钟；项目和 LocalHistory 不受影响"),
            tested_app_version: s("IntelliJ IDEA / PyCharm"),
            last_verified: verified(),
        },
        Rule {
            id: s("cargo-cache"),
            name: s("Cargo 下载缓存"),
            description: s("Rust Cargo 已下载的 crate 归档和解压源码缓存；下次构建会重新下载或解压，离线构建期间不要清理。"),
            category: s("package-manager"),
            mode: RuleMode::Dir,
            paths: paths(&[
                "%USERPROFILE%\\.cargo\\registry\\cache",
                "%USERPROFILE%\\.cargo\\registry\\src",
            ]),
            requires_admin: false,
            processes: vec![s("cargo"), s("rustc")],
            auto_close_background: false,
            min_age_days: 0,
            enabled: false,
            risk: s("medium"),
            rebuild_note: s("下次 cargo 构建会重新下载或解压 crate；离线构建会失败"),
            tested_app_version: s("Cargo"),
            last_verified: verified(),
        },
        Rule {
            id: s("pnpm-store"),
            name: s("pnpm 全局存储"),
            description: s("pnpm 内容寻址全局 store（默认 %LOCALAPPDATA%\\pnpm\\store）；下次 pnpm install 会重新下载包。已安装的 node_modules 通常仍可用。"),
            category: s("package-manager"),
            mode: RuleMode::Contents,
            paths: paths(&["%LOCALAPPDATA%\\pnpm\\store"]),
            requires_admin: false,
            processes: vec![],
            auto_close_background: false,
            min_age_days: 0,
            enabled: false,
            risk: s("medium"),
            rebuild_note: s("下次 pnpm install 会重新下载包；建议关闭正在运行的安装/构建任务后再清理"),
            tested_app_version: s("pnpm store v11"),
            last_verified: verified(),
        },
        Rule {
            id: s("python-cache"),
            name: s("Python 包管理器缓存（pip / uv）"),
            description: s("pip 和 uv 下载的 wheel/归档 HTTP 缓存；不影响已安装的 Python 包和虚拟环境。"),
            category: s("package-manager"),
            mode: RuleMode::Dir,
            paths: paths(&[
                "%LOCALAPPDATA%\\pip\\cache",
                "%LOCALAPPDATA%\\uv\\cache",
            ]),
            requires_admin: false,
            processes: vec![],
            auto_close_background: false,
            min_age_days: 0,
            enabled: false,
            risk: s("low"),
            rebuild_note: s("下次 pip/uv 安装会重新下载包；不影响已安装环境"),
            tested_app_version: s("pip / uv"),
            last_verified: verified(),
        },
        Rule {
            id: s("shader-cache"),
            name: s("DirectX / NVIDIA 着色器缓存"),
            description: s("Windows Direct3D 着色器缓存、NVIDIA DXCache 和 GLCache；首次启动游戏或图形应用时会重新编译着色器，可能稍慢。"),
            category: s("shader"),
            mode: RuleMode::Contents,
            paths: paths(&[
                "%LOCALAPPDATA%\\D3DSCache",
                "%LOCALAPPDATA%\\NVIDIA\\DXCache",
                "%LOCALAPPDATA%\\NVIDIA\\GLCache",
            ]),
            requires_admin: false,
            processes: vec![],
            auto_close_background: false,
            min_age_days: 0,
            enabled: false,
            risk: s("low"),
            rebuild_note: s("游戏或图形应用首次启动会重新编译着色器，可能稍慢"),
            tested_app_version: s("Windows 11 / NVIDIA"),
            last_verified: verified(),
        },
        Rule {
            id: s("delivery-optimization"),
            name: s("Windows 交付优化缓存"),
            description: s("Windows Update / Microsoft Store 使用的 Delivery Optimization 下载缓存；需要管理员权限。建议不要在更新或安装进行中清理。"),
            category: s("system-cache"),
            mode: RuleMode::Contents,
            paths: paths(&[
                "%SystemRoot%\\ServiceProfiles\\NetworkService\\AppData\\Local\\Microsoft\\Windows\\DeliveryOptimization\\Cache",
            ]),
            requires_admin: true,
            processes: vec![],
            auto_close_background: false,
            min_age_days: 0,
            enabled: false,
            risk: s("medium"),
            rebuild_note: s("需要时会重新下载更新/安装内容；不影响已安装的 Windows 更新"),
            tested_app_version: s("Windows 11"),
            last_verified: s(""),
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

pub fn save_rules(path: &Path, rf: &RuleFile) -> Result<Option<PathBuf>, String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("无法创建目录 {}: {e}", parent.display()))?;
        }
    }
    let backup = if path.exists() {
        let file_name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "rules.toml".into());
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S-%3f");
        let backup = path.with_file_name(format!("{file_name}.bak-{stamp}"));
        fs::copy(path, &backup)
            .map(|_| Some(backup))
            .unwrap_or(None)
    } else {
        None
    };
    let body = toml::to_string_pretty(rf).map_err(|e| format!("序列化规则失败: {e}"))?;
    let tmp = path.with_extension("toml.tmp");
    fs::write(&tmp, format!("{RULES_HEADER}{body}")).map_err(|e| format!("写入规则失败: {e}"))?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("替换规则文件失败: {e}")
    })?;
    Ok(backup)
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
        if crate::winutil::is_critical_process(p.trim()) {
            return Err(format!("规则 {} 不能引用关键系统进程: {p}", rule.id));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_rules_validate() {
        let rules = default_rules();
        let rf = RuleFile::new(rules);
        validate_rule_file(&rf).expect("default rules must validate");
        assert_eq!(rf.rules.len(), 24);
        assert_eq!(rf.rules.iter().filter(|r| r.enabled).count(), 4);
    }
}
