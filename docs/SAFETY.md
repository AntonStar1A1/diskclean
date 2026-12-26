# 安全模型与保护清单

DiskClean 的目标是“默认安全地清理缓存”，但清理操作本身是永久删除。本文记录程序实际执行的保护规则，方便用户审查和开发者修改。

## 删除语义

- `dir` 删除匹配到的目录/文件**本身**及目录内容（递归删除）。
- `contents` 删除匹配目录的**直接子项**（递归删除子目录），保留目录本身。
- `files` 删除匹配到的文件。
- 删除使用 `std::fs::remove_file` / `remove_dir`，**不进入回收站，不可恢复**。
- `min_age_days` 按目标（或 `contents` 的每个直接子项）的最新修改时间判断；`rules.toml` 中无时间戳时视为足够旧。
- 删除失败的文件记录到 `errors`（每条规则最多 30 条）、计入 `skipped_files`；不会中断其他文件或规则。
- `freed_bytes` 是成功删除文件的逻辑长度之和，不是 NTFS 分配大小；同一次清理的汇总也只统计成功删除的文件。

## 保护路径（运行时强制）

`is_protected` 在扫描和删除时都会检查；删除递归时每个文件/目录都会再次检查。保护采用“根目录 + 允许例外”的模式：位于受保护根之下的一切路径都受保护，除非路径本身或其祖先匹配 `allow` 列表。

路径会先经过规范化检查：只接受盘符绝对路径（如 `C:\...`），拒绝 UNC/设备路径（`\\?\`、`\\.\`、`\\host\share`）、相对路径、`.`/`..` 段、以点或空格结尾的段；随后用 Win32 `GetFullPathNameW` + `GetLongPathNameW` 解析长路径/8.3 短名后再匹配保护清单。规则在 `rules add` / `rules validate` 阶段也会做同样的路径校验，指向受保护路径或危险形式的规则会被拒绝。

### 精确根目录

以下目录**本身**永远不会被删除：

- 任何磁盘根目录（如 `C:\`）
- `%USERPROFILE%`
- `%LOCALAPPDATA%`
- `%APPDATA%`
- `%PROGRAMDATA%`
- `%SystemRoot%`

### 受保护根及其允许例外

| 受保护根 | 允许删除的例外（`allow` 模式） |
| --- | --- |
| `C:\Users` | `%USERPROFILE%\AppData`、`%USERPROFILE%\.npm` |
| `%USERPROFILE%` | `%USERPROFILE%\AppData`、`%USERPROFILE%\.npm` |
| `%LOCALAPPDATA%\Programs` | `%LOCALAPPDATA%\Programs\.@*-aidesktop.ready-*` |
| `%APPDATA%\Microsoft` | 无 |
| `%APPDATA%\Mozilla` | 无 |
| `%APPDATA%\Code` | 无 |
| `%LOCALAPPDATA%\Google` | 无 |
| `%LOCALAPPDATA%\Chromium` | 无 |
| `%LOCALAPPDATA%\Packages` | 无 |
| `%LOCALAPPDATA%\Microsoft\Windows` | 无 |
| `C:\Users\Public` | 无 |
| `%APPDATA%\npm` | `%APPDATA%\npm\node_modules\@anthropic-ai\.claude-code-*` |
| `%APPDATA%\Tencent` | `%APPDATA%\Tencent\xwechat\log\*.xlog` |
| `%APPDATA%\kingsoft` | `%APPDATA%\kingsoft\wps\addons\pool`、`%APPDATA%\kingsoft\wps\addons\data` |
| `C:\ProgramData\LGHUB` | `C:\ProgramData\LGHUB\cache` |
| `C:\ProgramData\Timi Personal Computing` | `C:\ProgramData\Timi Personal Computing\Update` |
| `C:\ProgramData\Adobe` | 无 |
| `C:\ProgramData\Microsoft` | 无 |
| `C:\ProgramData\Package Cache` | 无 |
| `C:\ProgramData\MySQL` | 无 |
| `C:\Windows` | `C:\Windows\Temp` |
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
| `%USERPROFILE%\.cargo` | 无 |
| `%USERPROFILE%\.m2` | 无 |
| `%USERPROFILE%\.gradle` | 无 |

注意：`allow` 模式本身也意味着该路径及其子路径允许；例如默认 `temp` 规则用 `contents` 模式保留 `C:\Windows\Temp` 目录，只清理内部内容；Edge 的 4 个缓存目录则由 `dir` 规则删除目录本身。

## 符号链接 / 联接点

- 扫描体积（`inspect_path`）遇到 reparse point 直接跳过，不进入、不统计。
- 通配符展开时不会从 reparse point 目录继续枚举。
- 规则顶层目标本身是 reparse point 时，扫描标为 `skipped_link`，清理直接跳过，不会删除链接目标。
- 递归删除目录内容时遇到 reparse point 子项：只删除链接/联接点**本身**（`remove_dir`/`remove_file`），不会进入或删除其指向的目标。

## 进程处理

- `processes` 用 `tasklist` 读取进程名，`has_window` 通过 `EnumWindows` + 可见性 + 非空标题判断。
- 规则相关进程有可见窗口：扫描 `needs_close`、清理跳过该规则并提示，不会自动关闭用户正在使用的程序。
- 只有后台进程（无可见窗口）且 `auto_close_background=true`：`taskkill /F /PID` 结束后等待 1.2 秒，再检查一次；仍存在则跳过该规则。
- 无 `auto_close_background`：有进程就跳过该规则。
- 进程名比较忽略大小写，并去掉规则中的 `.exe` 后缀。

## 管理员（UAC）

- GUI 启动时若自身不是管理员，会调用 `ShellExecuteW("runas")` 重新启动自己并带 `--elevated`；UAC 取消或启动失败时弹错误提示。
- CLI 在选中规则 `requires_admin=true` 且当前不是管理员、且没有 `--no-elevate` 时，会写临时请求/结果文件并通过 UAC 启动 `__elevated-clean` 子命令；父进程等待结果（最长 900 秒），然后把结果 JSON 原样输出。
- 非管理员进程执行 `requires_admin` 规则时跳过并报告 `needs_admin` / `skipped_needs_admin`。
- 提权后的进程仍然受保护清单约束；规则本身不因提权而绕过保护。

## 扫描/清理统计要点

- 大小使用 `metadata.len()`（逻辑长度），不是 NTFS 分配块大小；硬链接会被重复计数（尚未做 inode 去重）。
- `scan` 中 `total_files` 是所有规则文件数之和；`total_reclaimable_bytes` 只汇总 `status == "ok"` 的规则，`needs_admin` / `needs_close` 的规则仍计入 `total_bytes` 但不计入可立即清理量。
- `scan` 不会修改文件；`clean` 才执行删除。
- 日志写失败不会导致清理失败，但 `log_path` 会为 `null`。
- 错误列表每条规则最多保留 30 条；占用文件导致无法删除的目录会被保留，不会产生单独的目录跳过字段。

## 候选发现的保护判断

- `suggest` / `scan --suggest` 中 `protected=true` 表示：候选路径本身/其祖先命中保护根，或候选内部包含保护根（`contains_protected`）。这类候选不生成 `suggested_rule`。
- 即使 `protected=false`，草稿规则也必须在新增前由人工/AI 复核；自动生成的 `mode` 只是启发式。

## 测试与审查

现有单元测试（`cargo test`）覆盖：

- 通配符匹配（`*-updater`、`.claude-code-*`、`cache?`）
- 环境变量展开与路径模式匹配
- 保护判断（`C:\Windows\System32` / `WinSxS` 受保护；`C:\Windows\Temp\foo.tmp` 允许；`%APPDATA%\npm` 下 `.claude-code-*` 允许但正式目录受保护）
- 字节格式化

修改保护清单或删除逻辑时，必须同步更新本文件、`docs/RULES.md` 和相关测试，并在真实清理前用临时目录做沙盒验证。

## 已知限制

- 仅支持 Windows x64。
- 不做文件内容识别或哈希校验；“可清理”基于规则和路径，不是对数据价值的判断。
- 不自动恢复、不进回收站。
- 管理员 UAC 等待超时为 900 秒；取消 UAC 会返回错误。
- GUI 启动后不热重载 `rules.toml`；规则修改后需重启 GUI 或使用 CLI。
