# 安全模型与保护清单

DiskClean 是规则驱动的永久删除工具。本文记录当前实现实际执行的保护与边界，便于用户审查和开发者修改。

## 删除语义

- `dir` 删除匹配到的目录/文件**本身**及目录内容（递归删除）。
- `contents` 删除匹配目录的**直接子项**（递归删除子目录），保留目录本身。
- `files` 只删除匹配到的文件；**删除入口再次校验必须是文件**，名为 `*.xlog` 的目录不会按 files 模式被递归删除。
- 删除使用 `std::fs::remove_file` / `remove_dir`，**不进入回收站，不可恢复**。
- `min_age_days` 按目标（或 `contents` 的直接子项）的最新修改时间判断；`rules.toml` 中无时间戳时视为足够旧。
- 删除失败的文件记录到 `errors`（每条规则最多保留 30 条，其余计入 `errors_truncated`）；不会中断其他文件或规则。
- `freed_bytes` 是成功删除文件的逻辑长度之和，不是 NTFS 分配大小；清理后的 `remaining_bytes` 是重新扫描结果，`disk_free_delta_bytes` 是磁盘可用空间变化（可能受其他进程影响）。

## 保护路径（运行时强制）

`is_protected` 在扫描和删除时都会检查；删除递归时每个文件/目录都会再次检查。保护采用“根目录 + 允许例外”的模式：位于受保护根之下的一切路径都受保护，除非路径本身或其祖先匹配 `allow` 列表。

### 路径规范化

只接受盘符绝对路径（如 `C:\...`），拒绝：UNC/设备路径（`\\?\`、`\\.\`、`\\host\share`）、相对路径、`.`/`..` 段、以点或空格结尾的路径段。保护匹配前用 Win32 `GetFullPathNameW` + `GetLongPathNameW` 解析长路径/8.3 短名；规则在 `rules add` / `rules validate` 阶段也执行同样的路径与保护校验，危险或受保护规则会被拒绝。

### 精确根目录

以下目录**本身**永远不会被删除：

- 任何磁盘根目录（如 `C:\`）
- `C:\Users`
- `%USERPROFILE%`
- `%LOCALAPPDATA%`
- `%APPDATA%`
- `%PROGRAMDATA%`
- `%SystemRoot%`

### 受保护根及其允许例外

| 受保护根 | 允许删除的例外（`allow` 模式） |
| --- | --- |
| `%LOCALAPPDATA%\Programs` | `%LOCALAPPDATA%\Programs\.@*-aidesktop.ready-*` |
| `C:\Users` | `%USERPROFILE%\AppData`、`%USERPROFILE%\.npm`、`%USERPROFILE%\.cargo\registry\cache`、`%USERPROFILE%\.cargo\registry\src` |
| `%USERPROFILE%` | `%USERPROFILE%\AppData`、`%USERPROFILE%\.npm`、`%USERPROFILE%\.cargo\registry\cache`、`%USERPROFILE%\.cargo\registry\src` |
| `%APPDATA%\npm` | `%APPDATA%\npm\node_modules\@anthropic-ai\.claude-code-*` |
| `%APPDATA%\Tencent` | `%APPDATA%\Tencent\xwechat\log\*.xlog`、`%APPDATA%\Tencent\xwechat\radium\web\profiles\*\Cache` 等 7 个 WebView 缓存目录 |
| `%APPDATA%\kingsoft` | `%APPDATA%\kingsoft\wps\addons\pool`、`%APPDATA%\kingsoft\wps\addons\data` |
| `%APPDATA%\Microsoft` | 无 |
| `%APPDATA%\Mozilla` | 无 |
| `%APPDATA%\Code` | `Cache`、`Code Cache`、`GPUCache`、`CachedData`、`CachedExtensionVSIXs`、`Dawn*Cache`、`Service Worker\CacheStorage`、`Service Worker\ScriptCache` |
| `%APPDATA%\discord` | `Cache`、`Code Cache`、`GPUCache`、`Service Worker\CacheStorage`、`Service Worker\ScriptCache`、`Partitions\*\Cache`、`Partitions\*\Code Cache`、`Partitions\*\GPUCache` |
| `%APPDATA%\Slack` | `Cache`、`Code Cache`、`GPUCache`、`Service Worker\CacheStorage`、`Service Worker\ScriptCache`、`Partitions\*\Cache`、`Partitions\*\Code Cache`、`Partitions\*\GPUCache` |
| `%LOCALAPPDATA%\Google` | `%LOCALAPPDATA%\Google\Chrome\User Data\*\Cache`、`...\Code Cache`、`...\GPUCache`、`...\Service Worker\CacheStorage`、`...\Service Worker\ScriptCache`、`...\GrShaderCache`、`...\ShaderCache` |
| `%LOCALAPPDATA%\BraveSoftware` | `...\Brave-Browser\User Data\*\Cache`、`...\Code Cache`、`...\GPUCache`、`...\Service Worker\CacheStorage`、`...\Service Worker\ScriptCache`、`...\GrShaderCache`、`...\ShaderCache` |
| `%LOCALAPPDATA%\Vivaldi` | `...\User Data\*\Cache`、`...\Code Cache`、`...\GPUCache`、`...\Service Worker\CacheStorage`、`...\Service Worker\ScriptCache`、`...\GrShaderCache`、`...\ShaderCache` |
| `%LOCALAPPDATA%\Opera Software` | `...\Opera *\Cache`、`...\Code Cache`、`...\GPUCache`、`...\Service Worker\CacheStorage`、`...\Service Worker\ScriptCache`、`...\GrShaderCache`、`...\ShaderCache` |
| `%LOCALAPPDATA%\JetBrains` | `...\*\caches`、`...\index`、`...\jcef_cache`、`...\log`、`...\full-line` |
| `%LOCALAPPDATA%\Chromium` | 无 |
| `%LOCALAPPDATA%\Packages` | 无 |
| `%LOCALAPPDATA%\Microsoft\Windows` | 无 |
| `C:\Users\Public` | 无 |
| `C:\ProgramData\LGHUB` | `C:\ProgramData\LGHUB\cache` |
| `C:\ProgramData\Timi Personal Computing` | `C:\ProgramData\Timi Personal Computing\Update` |
| `C:\ProgramData\Adobe` | 无 |
| `C:\ProgramData\Microsoft` | 无 |
| `C:\ProgramData\Package Cache` | 无 |
| `C:\ProgramData\MySQL` | 无 |
| `C:\Windows` | `C:\Windows\Temp`、`%SystemRoot%\ServiceProfiles\NetworkService\AppData\Local\Microsoft\Windows\DeliveryOptimization\Cache` |
| `C:\Program Files` | 无 |
| `C:\Program Files (x86)` | 无 |
| `%LOCALAPPDATA%\Microsoft\Edge\User Data` | `Default\Service Worker\CacheStorage`、`Default\Service Worker\ScriptCache`、`Default\Code Cache`、`Default\Cache` |
| `%LOCALAPPDATA%\Mozilla\Firefox\Profiles` | `%LOCALAPPDATA%\Mozilla\Firefox\Profiles\*\cache2` |
| `%USERPROFILE%\Documents` | 无 |
| `%USERPROFILE%\Desktop` | 无 |
| `%USERPROFILE%\Pictures` | 无 |
| `%USERPROFILE%\Videos` | 无 |
| `%USERPROFILE%\Music` | 无 |
| `%USERPROFILE%\OneDrive` | 无 |
| `%USERPROFILE%\Downloads` | 无 |
| `%USERPROFILE%\.dsh` | 无 |
| `%USERPROFILE%\.vscode` | 无 |
| `%USERPROFILE%\.codex` | 无 |
| `%USERPROFILE%\.workbuddy` | 无 |
| `%USERPROFILE%\.rustup` | 无 |
| `%USERPROFILE%\.cargo` | `%USERPROFILE%\.cargo\registry\cache`、`%USERPROFILE%\.cargo\registry\src` |
| `%USERPROFILE%\.m2` | 无 |
| `%USERPROFILE%\.gradle` | 无 |

说明：`C:\Users` 只允许当前用户的 `AppData`、`.npm` 与 `.cargo` 的两个 registry 缓存目录；其他用户目录、`Projects`、聊天记录、IDE `LocalHistory`、浏览器登录数据等默认受保护。`allow` 模式也覆盖其子路径；默认 `temp` 规则用 `contents` 保留 `C:\Windows\Temp` 目录本身。

## 符号链接 / 联接点

- 扫描体积（`inspect_path`）遇到 reparse point 直接跳过，不进入、不统计。
- 通配符展开时不会从 reparse point 目录继续枚举。
- 规则顶层目标本身是 reparse point 时，扫描标为 `skipped_link`，清理直接跳过，不删除链接目标。
- 递归删除目录内容时遇到 reparse point 子项：只删除链接/联接点**本身**，不进入或删除其指向的目标。
- 已知限制：路径检查与删除之间仍存在 TOCTOU 竞态窗口（尚未改成全程 Win32 句柄级删除）；不要在清理期间修改目标目录结构。

## 进程处理

- `processes` 用 `tasklist` 读取进程名，`has_window` 通过 `EnumWindows` + 可见性 + 非空标题判断；每执行一条规则前会重新获取进程快照。
- 规则相关进程有可见窗口：扫描 `needs_close`、清理跳过并提示。
- 只有无可见窗口进程、界面勾选“自动结束后台进程”或 CLI `--auto-close`、且规则 `auto_close_background=true` 时，才会 `taskkill /F /PID` 结束并等 1.2 秒复查；默认不自动结束。
- 关键系统进程硬黑名单（`system`、`csrss`、`wininit`、`services`、`lsass`、`winlogon`、`svchost`、`explorer`、`dwm` 等）：规则不能引用，运行时也会跳过，绝不结束。
- 非管理员进程执行 `requires_admin` 规则时跳过并报告 `needs_admin` / `skipped_needs_admin`。

## 管理员（UAC）

- GUI 启动时不再自动请求管理员权限：先以当前权限扫描和展示规则；只有用户确认清理包含 `requires_admin` 的规则、或点击“确认后提权”时才通过 UAC 启动隐藏的 `--elevated-clean` 子进程，等待结果并校验 nonce；UAC 取消会显示清理失败，不删除任何文件。普通 UAC 拒绝时无需重启程序。
- GUI 提权请求使用单独的临时子目录和带 nonce 的固定文件名（`request-<nonce>.json` / `result-<nonce>.json` / `progress-<nonce>.json`）。helper 只接受位于请求目录内、文件名与 nonce 匹配的进度/结果路径；请求中的路径视为不可信输入，校验失败时拒绝写入且不执行清理。
- GUI 提权等待区分阶段：尚未检测到管理员清理启动时等待 UAC（900 秒）；清理已启动后结果等待最长 6 小时，并尽量通过进程名检测管理员子进程是否仍在运行。超时提示会区分“清理尚未开始”和“清理已启动但结果未返回/执行状态未确认”，后者提醒先检查日志、不要立即重试。
- CLI 在选中规则 `requires_admin=true` 且当前不是管理员、且没有 `--no-elevate` 时，写临时请求/结果文件（含 nonce），通过 UAC 启动隐藏的 `__elevated-clean` 子命令；父进程等待结果（最长 900 秒），校验 nonce 和 `ok`，失败返回退出码 6/7。
- 提权后的进程仍受保护清单约束；规则本身不因提权而绕过保护。

## 计划、日志与规则备份

- `scan --plan` 生成 10 分钟有效的计划（规则文件哈希 + 目标摘要）；`clean --plan` 在清理前重新校验，过期/规则变化/目标变化会拒绝执行（退出码 9）。计划不能替代执行时保护检查。
- 清理日志写入 `logs/clean-YYYYMMDD-HHMMSS-mmm-pid.json`，默认保留最近 20 份；`clean --no-log` 可禁用。日志包含删除/失败的路径文本，分享前请脱敏。
- 规则修改前自动备份为 `rules.toml.bak-<时间>`；`rules export`/`rules import` 用于迁移；`rules reset --force` 会覆盖为默认规则但保留备份。
- `DISKCLEAN_RULES` / `DISKCLEAN_LOG_DIR` 可被环境变量覆盖，运行前请确认来源可信。

## 扫描/清理统计要点

- 大小使用 `metadata.len()`（逻辑长度），不是 NTFS 分配块大小；硬链接可能重复计数。
- `scan` 中 `total_files` 是所有规则文件数之和；`total_reclaimable_bytes` 只汇总 `status == "ok"` 的规则。
- `scan`/`clean` 的 `ok` 在出现 `partial`/`error` 规则时为 `false`（`has_errors:true`）；`needs_admin`/`needs_close` 属预期跳过，不视为 error。
- 规则目标重叠会在 `RuleScan.overlaps_with` 标出；总字节仍按规则累加（未跨规则去重）。
- 清理报告给出 `freed_bytes`、`disk_free_delta_bytes`、`remaining_bytes`/`remaining_files` 三项对账；差额可能来自簇对齐、压缩/稀疏、硬链接或其他进程。

## 候选发现的保护判断

- `suggest` / `scan --suggest` 中 `protected=true`：候选本身/祖先命中保护根，或候选内部包含保护根（`contains_protected`）；不生成 `suggested_rule`。
- 即使 `protected=false`，草稿也需人工/AI 复核；自动 `mode` 只是启发式，草稿默认 `enabled=false`。

## 测试与审查

当前单元测试（`cargo test --lib`，9 个）覆盖：通配符、环境变量/模式、路径别名（`..`/尾点/设备路径/UNC/相对路径）、用户目录与浏览器/IDE/聊天软件配置保护、新缓存 allowlist、默认规则校验、Files 模式目录陷阱、字节格式化。

修改保护清单或删除逻辑时，必须同步更新本文件、`docs/RULES.md` 和相关测试，并在临时目录做沙盒验证；不要对真实个人目录测试删除。CI 见 `.github/workflows/ci.yml`。

## 已知限制与非目标

- 仅支持 Windows x64；不做文件内容识别/哈希校验；“可清理”基于规则和路径。
- 不自动恢复、不进回收站；GUI 确认窗口和 CLI `--yes` 是防误操作保护，不是备份。
- TOCTOU 竞态窗口尚未完全消除（见上）。
- 不做注册表清理、驱动清理、卸载器、隐私擦除、文件粉碎；不扩展规则到聊天记录、文档备份、离线下载。
- 无自动更新；更新请到 GitHub Releases 手动下载；不联网、不发送遥测。
