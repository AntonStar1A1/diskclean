# DiskClean

**Windows 磁盘缓存清理工具** —— Rust + egui，一个窗口、10 条内置规则、一键清理，同时提供面向 AI / 脚本的 JSON 命令行接口。

[![Release](https://img.shields.io/github/v/release/AntonStar1A1/diskclean)](https://github.com/AntonStar1A1/diskclean/releases)
[![License](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-0078D6)

> DiskClean 是规则驱动的缓存清理工具：内置规则只指向缓存、日志、旧更新包和中断残留，删除前逐项校验保护清单；保护清单之外的文件不会被规则自动涉及，但自定义规则仍需谨慎。详见 [docs/SAFETY.md](docs/SAFETY.md)。

## 目录

- [快速开始](#快速开始)
- [功能一览](#功能一览)
- [默认 10 条规则](#默认-10-条规则)
- [图形界面](#图形界面)
- [命令行与 AI 接口](#命令行与-ai-接口)
- [规则文件](#规则文件)
- [安全机制](#安全机制)
- [从源码构建](#从源码构建)
- [项目结构](#项目结构)
- [文档](#文档)
- [限制与注意事项](#限制与注意事项)

## 快速开始

### 普通用户

1. 打开 [Releases](https://github.com/AntonStar1A1/diskclean/releases)，下载 `diskclean-v0.1.2-windows-x64.zip` 并解压。
2. 双击 `diskclean.exe`（或 `启动 DiskClean.bat`），在 UAC 弹窗点“是”。
3. 窗口会自动扫描全部规则；默认勾选全部 10 条规则，可按需取消。
4. 点 **一键清理（已选 N 条）** 执行清理，完成后自动重新扫描并显示释放量。
5. 每次清理会在 `logs\clean-YYYYMMDD-HHMMSS-mmm-pid.json` 生成日志。

> **警告**：清理是永久删除（不进入回收站），且一键清理没有二次确认弹窗。执行前请先看扫描结果；有可见窗口的应用会跳过对应规则。

### AI / 脚本

```powershell
# 1) 扫描并输出 JSON（只读，安全）
.\diskclean-cli.exe scan --json
.\diskclean-cli.exe scan --suggest --min-mb 50 --json

# 2) 根据 candidates / suggested_rule 更新规则
.\diskclean-cli.exe rules add --file new-rule.json --replace --json

# 3) 清理（会永久删除，必须得到用户同意；--yes 是强制确认）
.\diskclean-cli.exe clean --all --yes --json
```

AI 推荐流程和完整 JSON 契约见 [docs/AI.md](docs/AI.md)；命令行参数见 [docs/CLI.md](docs/CLI.md)。

## 功能一览

- **10 条内置规则**：npm、Electron 更新器、安装残留、Edge、Firefox、Playwright、Temp、微信日志、WPS 插件、G HUB / 小米电脑管家，默认全部启用。
- **图形界面**：egui 原生窗口，中文显示，自动扫描、逐条勾选/全选、一键清理、清理后自动重扫。
- **AI / 脚本接口**：`scan`、`suggest`、`clean`、`rules` 全部支持 JSON 输出；`scan --suggest` 会找出大目录/缓存类候选并生成规则草稿。
- **规则可维护**：`rules.toml` 可直接手改，也可通过 `diskclean-cli rules add/remove/reset` 维护；支持 `%ENV%` 环境变量和单级通配符 `*` / `?`。
- **安全**：保护路径白名单、不跟随符号链接/联接点、占用文件自动跳过、可见窗口的应用不强制关闭、需要管理员时自动 UAC。
- **日志**：每次清理写结构化 JSON 报告，便于复查、排错和后续 AI 处理。
- **纯本地**：不联网、不上传任何数据；所有操作在本机完成。

## 默认 10 条规则

完整路径和细节见 [docs/RULES.md](docs/RULES.md)。

| ID | 用途 | 模式 | 管理员 | 说明 |
| --- | --- | --- | --- | --- |
| `npm-cache` | `%LOCALAPPDATA%\npm-cache`、`%USERPROFILE%\.npm` | `dir` | 否 | npm/npx 下载缓存，删后按需重下 |
| `electron-updater` | `%LOCALAPPDATA%\*-updater` | `dir` | 否 | 各 Electron 应用更新安装包 |
| `install-staging` | `%LOCALAPPDATA%\Programs\.@*-aidesktop.ready-*`、`%APPDATA%\npm\node_modules\@anthropic-ai\.claude-code-*` | `dir` | 否 | 仅清理超过 1 天的安装残留 |
| `edge-cache` | `%LOCALAPPDATA%\Microsoft\Edge\User Data\Default\...` 下 4 个缓存目录 | `dir` | 否 | Edge 有窗口时跳过；仅后台进程时自动结束 |
| `firefox-cache` | `%LOCALAPPDATA%\Mozilla\Firefox\Profiles\*\cache2` | `dir` | 否 | 同上 |
| `playwright` | `%LOCALAPPDATA%\ms-playwright` | `dir` | 否 | 用 Playwright 时需重新 `npx playwright install` |
| `temp` | `%LOCALAPPDATA%\Temp`、`C:\Windows\Temp` | `contents` | 否（部分文件需管理员） | 只清目录内容，占用文件跳过 |
| `wechat-logs` | `%APPDATA%\Tencent\xwechat\log\*.xlog` | `files` | 否 | 只删 .xlog，不关微信、不碰聊天记录 |
| `wps-addons` | `%APPDATA%\kingsoft\wps\addons\pool`、`...\data` | `dir` | 否 | WPS 下次启动会重新下载 |
| `programdata` | `C:\ProgramData\LGHUB\cache`、`C:\ProgramData\Timi Personal Computing\Update` | `contents` | 是 | 先关/结束后台 G HUB 进程，保留目录本身 |

## 图形界面

1. 启动后自动请求一次管理员权限（`diskclean.exe --no-elevate` 可跳过，仅用于测试；管理员规则会显示 `needs_admin`）。
2. 自动扫描并显示每条规则的**大小、文件数、状态**（`ok` / `needs_admin` / `needs_close` / `partial` / `error` 等）。
3. 默认勾选全部 10 条规则；可逐条取消/勾选，或用 **全选 / 全不选**。
4. **扫描** 重新估算；**一键清理（已选 N 条）** 按勾选规则删除，结束后自动重新扫描。
5. 当前规则文件、日志位置和界面状态见上方提示；`AI/命令行接口` 一行给出了 CLI 入口。

界面说明与截图：[`screenshot.png`](screenshot.png)。

## 命令行与 AI 接口

发行包包含两个可执行文件：

| 程序 | 用途 |
| --- | --- |
| `diskclean.exe` | 图形界面，自动请求管理员权限 |
| `diskclean-cli.exe` | 命令行 / AI 接口，支持 `--json` |

常用命令：

```bat
diskclean-cli.exe help
diskclean-cli.exe version
diskclean-cli.exe scan --json
diskclean-cli.exe scan --suggest --min-mb 50 --json
diskclean-cli.exe suggest --min-mb 200 --json
diskclean-cli.exe rules list --json
diskclean-cli.exe rules validate --json
diskclean-cli.exe rules add --file new-rule.json --replace --json
diskclean-cli.exe rules remove edge-cache --json
diskclean-cli.exe clean --all --yes --json
diskclean-cli.exe clean --rule npm-cache,edge-cache --yes --json
```

完整参数、退出码、JSON 字段与状态枚举见：

- [docs/CLI.md](docs/CLI.md) —— 命令行参考
- [docs/AI.md](docs/AI.md) —— AI/Agent 契约与工作流
- [docs/RULES.md](docs/RULES.md) —— 规则字段和匹配语义
- [docs/SAFETY.md](docs/SAFETY.md) —— 保护清单、删除语义和限制

## 规则文件

- 位置：默认与程序同目录的 `rules.toml`；可用环境变量 `DISKCLEAN_RULES` 指向其他路径。
- 首次运行时若文件不存在，会写入内置的 10 条默认规则。
- 可用 `diskclean-cli rules add --file rule.json` 更新，也可手动编辑；格式错误时 `rules validate` 会报出原因。
- 传入 `rules add` 的 JSON 可以是单条规则对象、规则数组，或 `{"version":1,"rules":[...]}`；支持 UTF-8 BOM。
- 在 PowerShell 中调用建议用 `--file` 或 `--file -`（通过管道），避免 JSON 引号被二次解析。

## 安全机制

- **保护路径**：`%USERPROFILE%` 及其常见个人目录、`.dsh` 等工具目录、`C:\Windows`（仅 `Temp` 例外）、`C:\Program Files`、`C:\Program Files (x86)`、`C:\ProgramData\Adobe/Microsoft/Package Cache/MySQL`、Edge/Firefox 配置、`%APPDATA%\npm`、`%APPDATA%\Tencent`、`%APPDATA%\kingsoft` 等全部受保护，仅明确允许的子路径可删。完整清单见 [docs/SAFETY.md](docs/SAFETY.md)。
- **白名单式删除**：规则命中的每个目录/文件在删除前都会再次经过保护检查；目标内部若含受保护路径也会跳过并记录错误。
- **不跟随链接**：符号链接/联接点（reparse point）不会被遍历；顶层目标若本身是链接则跳过；递归删除时只删除链接本身，不删除链接目标。
- **占用文件跳过**：删除失败的文件记录到 `errors` / `skipped_files`，不中断其他规则。
- **进程处理**：有可见窗口的应用正在运行时跳过该规则；仅后台进程且规则 `auto_close_background=true` 时才结束进程，等待 1.2 秒后复查。
- **管理员**：非管理员时 `requires_admin` 规则被跳过（`needs_admin`）；GUI 启动时提权；CLI 在需要时弹 UAC 并在 900 秒内等待结果。
- **永久删除**：清理不进入回收站，且没有二次确认弹窗（CLI 用 `--yes` 强制确认）。

## 从源码构建

环境要求：Windows 10/11 x64、Rust 1.96+ 与 MSVC 工具链（本仓库在 Rust 1.96.1 上构建）。

```powershell
cargo test
cargo build --release --bins
# 可选：把产物复制到程序目录（等价于 build.ps1）
copy target\release\diskclean.exe .
copy target\release\diskclean-cli.exe .
```

产物：

- `target\release\diskclean.exe`：GUI（约 11.7 MB）
- `target\release\diskclean-cli.exe`：CLI / AI 接口（约 1 MB）

`build.ps1` 会重新构建并复制两个 exe。测试目前是 7 个单元测试（通配符、环境变量/模式、路径别名防护、用户目录/浏览器配置保护、Files 模式目录陷阱、字节格式化等）。

## 项目结构

```text
.
├─ src/
│  ├─ lib.rs        共享库入口
│  ├─ model.rs      数据结构、JSON 输出格式、状态枚举
│  ├─ rules.rs      默认 10 条规则、rules.toml 读写与校验
│  ├─ fsutil.rs     路径/env/通配符、保护清单、扫描体积、删除实现
│  ├─ scan.rs       规则扫描与 ScanReport 组装
│  ├─ clean.rs      清理、进程处理、CleanReport 与日志
│  ├─ suggest.rs    候选目录发现与规则草稿生成
│  ├─ winutil.rs    Win32：管理员检测、UAC、进程、磁盘空间
│  ├─ main.rs       egui 图形界面
│  └─ cli.rs        命令行、JSON 输出、提权流程
├─ rules.toml       默认规则文件
├─ Cargo.toml       Rust 依赖与两个 binary 定义
├─ build.ps1        构建并复制 exe 的脚本
├─ diskclean.exe    GUI 预编译产物
├─ diskclean-cli.exe CLI 预编译产物
├─ 启动 DiskClean.bat
├─ docs/            详细文档
├─ AGENTS.md        给 AI agent 的仓库说明
├─ CONTRIBUTING.md  贡献指南
├─ CHANGELOG.md     版本记录
└─ LICENSE          MIT
```

## 文档

| 文档 | 面向 | 内容 |
| --- | --- | --- |
| [README.md](README.md) | 所有人 | 项目总览、快速开始、默认规则、构建方式 |
| [AGENTS.md](AGENTS.md) | AI / Agent | 项目约束、常用命令、修改代码/规则/发布时的清单 |
| [docs/CLI.md](docs/CLI.md) | 脚本 / AI | 所有命令、参数、退出码、环境变量 |
| [docs/AI.md](docs/AI.md) | AI / Agent | JSON 数据契约、候选审查清单、推荐工作流 |
| [docs/RULES.md](docs/RULES.md) | 用户 / AI | 规则字段、匹配语义、默认规则详情、新增规则示例 |
| [docs/SAFETY.md](docs/SAFETY.md) | 用户 / 审查者 | 保护路径清单、删除/链接/进程/UAC 行为、限制 |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | 开发者 | 模块职责、数据流、提权流程、构建与发布 |
| [CONTRIBUTING.md](CONTRIBUTING.md) | 贡献者 | 开发环境、测试、提交与发布流程 |

## 限制与注意事项

- 仅支持 Windows 10/11 x64。
- 清理是永久删除且不可恢复；请先 `scan` 确认结果。
- 统计大小是文件逻辑长度（`metadata.len()`），不是 NTFS 压缩/稀疏/分配后占用；`total_reclaimable_bytes` 只汇总状态为 `ok` 的规则。
- 规则文件使用严格解析（未知字段会报错）；新增字段需同步更新 `src/model.rs` 与文档。
- 日志写入失败不会中断清理，此时返回的 `log_path` 为 `null`。
- 规则修改后需重启 GUI 或让 CLI 重新执行（CLI 每次调用都会读取规则文件）；GUI 运行时不会热重载规则。
- 当前候选发现 `suggest` 只查看指定根的**直接子项**（`--path` 可深入某目录），按大小和名称关键词筛选；`suggested_rule` 只是草稿，AI 必须复核 `protected`、`mode`、`processes`、`min_age_days`。

## License

[MIT](LICENSE) © 2026 DiskClean contributors
