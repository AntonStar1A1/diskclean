# DiskClean

Rust + egui 写的 Windows 磁盘缓存清理工具：一个窗口、10 条内置清理规则、一键清理，并附带一个给 AI / 脚本用的命令行接口（`diskclean-cli.exe`）。

清理规则来自一次针对本机 C 盘的实际清理，只删缓存、日志、旧更新包和中断残留，不碰个人文件、系统组件和已安装程序。

## 文件

| 文件 | 作用 |
| --- | --- |
| `diskclean.exe` | 图形界面（双击启动，自动请求一次管理员权限） |
| `diskclean-cli.exe` | 命令行 / AI 接口，支持 `--json` 结构化输出 |
| `rules.toml` | 规则文件，可直接手改，也可用 `diskclean-cli rules` 增删改 |
| `启动 DiskClean.bat` | 双击启动 GUI 的快捷方式 |
| `README.md` | 本文件 |
| `LICENSE` | MIT |
| `logs/` | 每次清理自动生成的 JSON 日志（首次清理后出现） |
| `src/`、`Cargo.toml` | 源码，可用 `cargo build --release --bins` 重新编译 |

## 图形界面

1. 双击 `diskclean.exe`（或 `启动 DiskClean.bat`），在 UAC 弹窗点"是"。
2. 启动后自动扫描全部规则，显示每条规则的大小、文件数、状态（可清理 / 需要管理员 / 需关闭应用 / 部分错误）。
3. **默认勾选全部 10 条规则**；可以手动取消/勾选，"全选"/"全不选"一键切换。
4. 点 **扫描** 重新估算；点 **一键清理（已选 N 条）** 直接按勾选规则删除，结束后自动重新扫描并显示释放量。
5. 被占用的文件自动跳过，不会卡死；需要关闭的应用如果有可见窗口会**跳过该规则并在界面提示**，只有后台进程时会自动结束后清理（浏览器、WPS、G HUB）。

### 默认 10 条规则

| ID | 内容 | 路径（支持 `%VAR%` 和 `*`） | 模式 | 管理员 | 备注 |
| --- | --- | --- | --- | --- | --- |
| `npm-cache` | npm 缓存 | `%LOCALAPPDATA%\npm-cache`、`%USERPROFILE%\.npm` | dir | 否 | 删后按需重下 |
| `electron-updater` | Electron 更新器缓存 | `%LOCALAPPDATA%\*-updater` | dir | 否 | 含 pending/installer |
| `install-staging` | 安装更新残留 | `%LOCALAPPDATA%\Programs\.@*-aidesktop.ready-*`、`%APPDATA%\npm\node_modules\@anthropic-ai\.claude-code-*` | dir | 否 | 仅清理超过 1 天的残留 |
| `edge-cache` | Edge 缓存 | `%LOCALAPPDATA%\Microsoft\Edge\User Data\Default\{Service Worker\CacheStorage,Service Worker\ScriptCache,Code Cache,Cache}` | dir | 否 | Edge 有窗口时跳过 |
| `firefox-cache` | Firefox 缓存 | `%LOCALAPPDATA%\Mozilla\Firefox\Profiles\*\cache2` | dir | 否 | Firefox 有窗口时跳过 |
| `playwright` | Playwright 内核 | `%LOCALAPPDATA%\ms-playwright` | dir | 否 | 用 Playwright 时需重跑 `npx playwright install` |
| `temp` | 临时文件 | `%LOCALAPPDATA%\Temp`、`C:\Windows\Temp`（清理目录内容） | contents | 否（Windows\Temp 部分文件需要管理员） | 占用中的文件跳过 |
| `wechat-logs` | 微信旧日志 | `%APPDATA%\Tencent\xwechat\log\*.xlog` | files | 否 | 只删 .xlog，不关闭微信，不碰聊天记录 |
| `wps-addons` | WPS 插件缓存 | `%APPDATA%\kingsoft\wps\addons\pool`、`...\data` | dir | 否 | WPS 下次启动自动重新下载 |
| `programdata` | G HUB 缓存 + 小米电脑管家旧更新包 | `C:\ProgramData\LGHUB\cache`、`C:\ProgramData\Timi Personal Computing\Update`（清理内容） | contents | 是 | 会先结束后台 `lghub_updater` 等 |

### 安全机制

- 删除前逐项校验路径白名单；以下位置**永远不会被删除**：`%USERPROFILE%` 根目录及其 `Documents/Desktop/Pictures/Videos/Music/OneDrive/Downloads`、`.dsh/.vscode/.codex/.workbuddy/.rustup/.cargo/.m2/.gradle`，`C:\Windows`（只允许 `Temp` 内的内容）、`C:\Program Files`、`C:\Program Files (x86)`、`C:\ProgramData\Adobe/Microsoft/Package Cache/MySQL`，`%APPDATA%\npm`（只允许 `.claude-code-*` 暂存目录）、`%APPDATA%\Tencent`（只允许 `.xlog`）、`%APPDATA%\kingsoft`（只允许 WPS 插件目录）、Edge 配置（只允许 4 个缓存目录）、Firefox 配置（只允许 `cache2`）、`%LOCALAPPDATA%\Programs`（只允许暂存目录）、`LGHUB`（只允许 `cache`）、`Timi Personal Computing`（只允许 `Update`）。
- 符号链接 / 联接点（reparse point）一律不跟随、不删除其目标；清理递归时遇到会跳过。
- 规则匹配到的目录/文件如果命中保护规则，扫描时会标为 `protected`，清理时拒绝删除。
- 删除被占用文件时记录错误并跳过，不中断其他规则。
- 需要管理员权限的规则在非管理员进程里会显示 `needs_admin` 并在清理时跳过；GUI 启动时自动提权。
- 有可见窗口的应用正在运行时会跳过对应规则（不关闭用户正在用的程序）；仅后台进程且规则允许 `auto_close_background` 时才会结束后台进程后清理。

## 规则文件 `rules.toml`

默认位于程序所在目录（可用环境变量 `DISKCLEAN_RULES` 指向其他位置）。字段说明：

```toml
version = 1

[[rules]]
id = "my-rule"              # ASCII 字母/数字/-_.，唯一
name = "显示名称"
description = "可选说明"
category = "cache"
mode = "dir"                # dir | contents | files
paths = ["%LOCALAPPDATA%\\SomeApp\\Cache"]  # %VAR%，* 和 ? 匹配单级路径段
requires_admin = false
processes = []              # 必须关闭的进程名（不带 .exe，小写）
auto_close_background = false
min_age_days = 0            # 只删最新内容也超过 N 天的目标（0=不限）
enabled = true              # 默认勾选，且 --all 会包含
```

- `dir`：删除匹配到的目录/文件本身。
- `contents`：删除匹配目录里的内容，保留目录。
- `files`：删除匹配到的文件（例如 `*.xlog`）。
- 路径通配符只匹配单个路径段（如 `*-updater`、`.claude-code-*`），大小写不敏感。

## AI / 命令行接口

所有命令都支持 `--json` 输出（stdout 纯 JSON；错误用 `{"ok":false,"error":"..."}`，人类可读输出走 stderr）。

### 扫描

```bat
diskclean-cli.exe scan --json
diskclean-cli.exe scan --suggest --min-mb 50 --json
diskclean-cli.exe scan --rule edge-cache --json
```

`scan` 输出示例字段：

```json
{
  "schema_version": 1,
  "ok": true,
  "admin": false,
  "rules_path": "D:\\APP\\Tool\\diskclean\\rules.toml",
  "scanned_at": "2026-12-26 11:20:00",
  "disk": { "drive": "C:", "total_bytes": 157286395904, "free_bytes": 39019192320 },
  "rules": [
    {
      "id": "edge-cache",
      "name": "Edge 浏览器缓存",
      "mode": "dir",
      "requires_admin": false,
      "enabled": true,
      "bytes": 182000000,
      "files": 1200,
      "status": "ok",
      "message": "清理时会自动结束后台进程: msedge",
      "running_processes": ["msedge"],
      "targets": [ { "path": "...", "exists": true, "bytes": 123, "files": 4, "status": "ok" } ]
    }
  ],
  "total_bytes": 260000000,
  "total_files": 2636,
  "total_reclaimable_bytes": 78000000
}
```

状态值：`ok`（可清理）/ `needs_admin` / `needs_close`（有窗口占用）/ `partial`（部分读不到）/ `error` / `protected`（目标命中保护）/ `skipped_recent` / `skipped_link`。

`--suggest` 额外输出 `candidates`（按体积排序，默认最小 50 MB）：
- `path` / `bytes` / `files` / `root` / `reason`
- `covered_by`：候选路径已被哪些现有规则覆盖（候选在该规则目标之内）
- `protected`：候选位于受保护区域，或候选内部包含受保护路径（此时不会给规则草稿）
- `suggested_rule`：AI 可参考的规则草稿（需要复核，尤其是 `mode`）

候选发现范围默认是 `%LOCALAPPDATA%`、`%APPDATA%`、`%PROGRAMDATA%` 的直接子目录；`suggest --path DIR` 可以深入某个目录。该扫描会统计每个候选的体积，耗时取决于目录大小（本机 500 MB 阈值约 9 秒）。

### 升级/新增规则

```bat
diskclean-cli.exe rules list --json
diskclean-cli.exe rules path
diskclean-cli.exe rules validate --json
diskclean-cli.exe rules add --file new-rule.json --replace --json
diskclean-cli.exe rules add --file - --json          :: 从 stdin 读 JSON
diskclean-cli.exe rules add --rule-json "{\"id\":...}" --json
diskclean-cli.exe rules remove ID --json
diskclean-cli.exe rules reset --force --json
```

JSON 可以是单条规则对象、规则数组，或 `{"version":1,"rules":[...]}`。写入带 BOM 的文件也能正确处理。在 PowerShell 里调用时建议用 `--file` 或管道传到 `--file -`，避免 PowerShell 对 JSON 引号的二次解析。

### 清理（会实际删除）

```bat
diskclean-cli.exe clean --all --yes --json
diskclean-cli.exe clean --rule npm-cache,edge-cache --yes --json
diskclean-cli.exe clean --all --yes --no-auto-close --json
diskclean-cli.exe clean --all --yes --no-elevate --json
```

- 必须带 `--yes`（防止误调用）。
- 需要管理员规则时，非管理员下会自动通过 UAC 启动同一程序提权，并把结果 JSON 返回；`--no-elevate` 则不提权（管理员规则会被跳过）。
- 清理完成后自动写 `logs/clean-YYYYMMDD-HHMMSS.json`（可用 `DISKCLEAN_LOG_DIR` 覆盖），并把路径放进返回值的 `log_path`。
- 一份清理报告包含 `disk_before` / `disk_after`、总释放量、每条规则的 `status` / `freed_bytes` / `deleted_files` / `skipped_files` / `errors`。

### 推荐给 AI 的工作流

1. `diskclean-cli.exe scan --json` —— 让软件去遍历文件，AI 只读结构化结果，省 token。
2. `diskclean-cli.exe scan --suggest --min-mb 50 --json` —— 让软件找候选目录、给草稿规则。
3. AI 根据 `candidates` 和 `suggested_rule` 判断（忽略 `protected=true`，复核 `mode`、`processes`、`min_age_days` 等），必要时 `rules add --file` / `rules remove`。
4. `diskclean-cli.exe scan --json` 验证新规则大小和状态。
5. 经用户同意后执行 `diskclean-cli.exe clean --all --yes --json`；根据返回的每个规则状态和 `errors` 再判断是否需要调整规则。

## 从源码重新构建

需要 Rust 1.96+（本机已有 stable + MSVC）。在项目目录：

```bat
cargo build --release --bins
copy target\release\diskclean.exe .
copy target\release\diskclean-cli.exe .
```

产物：`target\release\diskclean.exe`（GUI，约 11.7 MB）和 `diskclean-cli.exe`（约 1 MB）。`cargo test` 会跑通单元测试（通配符、环境变量、路径保护、字节格式化）。

## 注意事项

- 清理是不可恢复的，规则只覆盖缓存类路径。希望保留某个应用缓存时，在界面取消勾选，或把 `rules.toml` 里对应 `enabled` 改为 `false`。
- GUI 启动时默认请求管理员权限；如果想不弹 UAC 测试，可运行 `diskclean.exe --no-elevate`（管理员规则会显示为 `needs_admin` 并跳过）。
- 日志默认写在程序目录 `logs\`；程序目录不可写时（例如放在只读目录）会把清理继续做完但 `log_path` 为空，建议把程序放在可写目录。
- 规则文件是纯文本，修改后重启 GUI 或直接执行一次 `diskclean-cli scan` 即可生效；GUI 启动时读取。
