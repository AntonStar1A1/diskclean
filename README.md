# DiskClean

**给人和 AI Agent 共用的可审计 Windows 磁盘清理工具** —— Rust + egui，GUI 一键清理，CLI/AI 提供 JSON 契约、规则草稿与审计日志。

[![Release](https://img.shields.io/github/v/release/AntonStar1A1/diskclean)](https://github.com/AntonStar1A1/diskclean/releases)
[![License: MITNC-1.0](https://img.shields.io/badge/License-MITNC--1.0-red.svg)](LICENSE)
![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-0078D6)

> 它不是系统优化器：只做规则驱动的缓存、日志、旧更新包和安装残留清理。所有删除都可回溯到规则路径、扫描状态、清理日志和保护检查；不会清理注册表、驱动、隐私或做文件粉碎。删除前请先看扫描预览和确认窗口，保护清单见 [docs/SAFETY.md](docs/SAFETY.md)。

## 为什么是 DiskClean

- **规则可审计**：`rules.toml` 是纯文本；每条规则有路径、模式、风险等级、重建说明和验证日期。
- **人机共用**：GUI 负责预览/确认/中文状态；`diskclean-cli.exe` 提供纯 JSON 输出、稳定错误码和计划令牌（plan_id），Agent 不用自己递归扫盘。
- **默认安全**：首次只默认勾选低风险缓存（npm、Temp、Edge、Firefox）；其他规则需显式勾选；清理前必须确认。
- **纯本地**：不联网、不上传遥测；规则和日志都在本机，日志默认只保留最近 20 份。

## 快速开始

### 普通用户

1. 打开 [Releases](https://github.com/AntonStar1A1/diskclean/releases)，下载 `diskclean-v0.2.3-windows-x64.zip` 并解压（压缩包内有 `DiskClean-v0.2.3/` 顶层目录）。
2. 双击 `diskclean.exe`（或 `启动 DiskClean.bat`）。程序启动时**不会**弹 UAC；先以普通权限读取规则并自动扫描，只有你确认清理需要管理员的规则时才请求提权。
3. 主界面按用途分组，每个规则占一行：复选框、名称、预计释放量、中文状态、影响说明；默认只勾选 **npm-cache、temp、edge-cache、firefox-cache** 四条低风险规则，其余收在“更多项目”中。
4. 点击某行的“详情”查看完整说明和目标路径；需要更多清理时展开“更多项目”再勾选其他规则。
5. 点主按钮 **清理已选项目 · 预计释放 X**，确认窗口会分类列出可执行项、将跳过/受限项和可能结束的后台进程；确认后才永久删除（需要管理员的项此时才弹 UAC）。
6. 清理完成后主界面顶部显示绿色结果条：释放量、文件数、跳过数、每条规则的清理结果、清理后剩余量和日志路径；随后自动重新扫描。日志在 `logs\`（默认保留最近 20 份），规则备份为 `rules.toml.bak-<时间>`。

> 首次试跑建议只勾 1–2 条低风险缓存（如 `npm-cache`），查看日志后再放开其他规则。清理是永久删除，不进入回收站。

### AI / 脚本

```powershell
# 1) 只读扫描 + 候选发现，并生成计划令牌（默认 10 分钟有效）
.\diskclean-cli.exe scan --suggest --min-mb 50 --plan --json

# 2) 基于 candidates / suggested_rule 复核并更新规则
.\diskclean-cli.exe rules add --file new-rule.json --replace --json

# 3) 验证规则并生成新计划（目标或规则变化会使旧计划失效）
.\diskclean-cli.exe rules validate --json
.\diskclean-cli.exe scan --plan --json

# 4) 仅在用户明确同意后执行清理（--plan 会校验规则文件和目标清单未变化）
.\diskclean-cli.exe clean --plan PLAN_ID --yes --json
```

AI 完整契约、退出码、错误码和字段说明见 [docs/AI.md](docs/AI.md) 与 [docs/CLI.md](docs/CLI.md)。

## 默认 24 条规则

默认勾选（`enabled=true`）：`npm-cache`、`temp`、`edge-cache`、`firefox-cache`。其余默认不勾选，可手工勾选或用 `--rule` 指定。完整路径见 [docs/RULES.md](docs/RULES.md)。

| ID | 用途 | 模式 | 默认勾选 | 风险 | 备注 |
| --- | --- | --- | --- | --- | --- |
| `npm-cache` | npm/npx 下载缓存 | `dir` | ✅ | low | 删后按需重下 |
| `electron-updater` | Electron 更新器安装包缓存 | `dir` | ❌ | medium | 仅处理 1 天前，更新时重下 |
| `install-staging` | 安装更新残留 | `dir` | ❌ | medium | 仅处理 1 天前 |
| `edge-cache` | Edge 4 个缓存目录 | `dir` | ✅ | low | 有窗口时跳过 |
| `firefox-cache` | Firefox `cache2` | `dir` | ✅ | low | 有窗口时跳过 |
| `playwright` | Playwright 浏览器内核 | `dir` | ❌ | high | 需重新 `npx playwright install` |
| `temp` | 用户/Windows 临时文件内容 | `contents` | ✅ | low | 仅处理 1 天前，保留目录 |
| `wechat-logs` | 微信 `*.xlog` 日志 | `files` | ❌ | low | 不关微信、不碰聊天记录 |
| `wps-addons` | WPS 插件池/数据 | `dir` | ❌ | medium | WPS 下次启动重新下载 |
| `programdata` | G HUB 缓存 + 小米电脑管家更新包 | `contents` | ❌ | medium | 需管理员；保留目录 |
| `chrome-cache` | Google Chrome 浏览器缓存 | `dir` | ❌ | low | 首次访问网站会重新下载缓存；不影响书签、密码、扩展和登录状态 |
| `brave-cache` | Brave 浏览器缓存 | `dir` | ❌ | low | 首次访问网站会重新下载缓存；不影响书签、密码、扩展和登录状态 |
| `vivaldi-cache` | Vivaldi 浏览器缓存 | `dir` | ❌ | low | 首次访问网站会重新下载缓存；不影响书签、密码、扩展和登录状态 |
| `opera-cache` | Opera 浏览器缓存 | `dir` | ❌ | low | 首次访问网站会重新下载缓存；不影响书签、密码、扩展和登录状态 |
| `discord-cache` | Discord 缓存 | `dir` | ❌ | low | 下次启动会重新下载界面资源；不影响聊天记录、账号或设置 |
| `slack-cache` | Slack 缓存 | `dir` | ❌ | low | 下次启动会重新下载界面资源；不影响消息记录、账号或设置 |
| `wechat-web-cache` | 微信内置浏览器缓存 | `dir` | ❌ | low | 首次打开小程序或网页会重新加载缓存；聊天记录、图片、文件和账号数据不受影响 |
| `vscode-cache` | VS Code 缓存 | `dir` | ❌ | low | VS Code 会重新生成缓存；已安装扩展和用户设置不受影响 |
| `jetbrains-cache` | JetBrains IDE 缓存 | `dir` | ❌ | medium | 下次打开项目会重新建立索引，可能需要几分钟；项目和 LocalHistory 不受影响 |
| `cargo-cache` | Cargo 下载缓存 | `dir` | ❌ | medium | 下次 cargo 构建会重新下载或解压 crate；离线构建会失败 |
| `pnpm-store` | pnpm 全局存储 | `contents` | ❌ | medium | 下次 pnpm install 会重新下载包；建议关闭正在运行的安装/构建任务后再清理 |
| `python-cache` | Python 包管理器缓存（pip / uv） | `dir` | ❌ | low | 下次 pip/uv 安装会重新下载包；不影响已安装环境 |
| `shader-cache` | DirectX / NVIDIA 着色器缓存 | `contents` | ❌ | low | 游戏或图形应用首次启动会重新编译着色器，可能稍慢 |
| `delivery-optimization` | Windows 交付优化缓存 | `contents` | ❌ | medium | 需要时会重新下载更新/安装内容；不影响已安装的 Windows 更新 |

## 图形界面

- 任务页采用浅灰背景、白色内容面板和蓝绿色主操作色；内容最大宽度 1320 px 并居中。宽窗口为“规则列表 + 右侧清理摘要”，窄窗口自动改为上下堆叠。
- 顶栏显示产品名/版本、管理员权限状态和“帮助”；**扫描概况**显示上次扫描时间、磁盘可用空间、扫描状态和“重新扫描”；启动时不请求 UAC，只有确认清理管理员规则时才弹 UAC。
- 规则按用途分组（包管理器缓存、浏览器缓存、系统临时文件等），每行自适应宽度：复选框、名称、预计释放量（右对齐）、独立状态标签、说明与影响自然换行；默认只显示并勾选 4 条低风险规则，其余收进“更多项目”（展开后使用同一行布局，并提供“全选更多项目 / 全不选”按钮；只影响更多项目，不会改动默认低风险项的已选状态）。
- 零字节规则显示灰色的 **当前无可清理内容**，不会显示绿色“可清理”；需管理员、需关闭应用、部分失败、跳过较新等状态带一句白话说明和对应的下一步按钮（提权 / 已处理重扫 / 重扫 / 详情）。
- **清理摘要**显示已选数量、预计可释放大小和主按钮 **清理已选项目 · 预计释放 X**；扫描超过 5 分钟视为过期，清理按钮禁用并提示重新扫描。自动结束后台进程放在“高级设置”区域并解释影响，默认关闭。
- 页面顶部在扫描/清理/清理后复查时显示进行中区域：spinner、当前阶段、已用时间；清理时按规则显示“正在处理：规则名 · 已完成 X / N 项”和规则进度条。等待 UAC 时显示“等待管理员确认”；清理结束后自动复查时显示“正在复查清理结果”。
- 只有空闲且扫描结果确实超过 5 分钟时才显示过期警告；清理或复查持续超过 5 分钟也不会误报旧扫描过期。清理期间规则勾选、重新扫描、清理按钮和全选按钮均禁用，避免重复启动任务。
- 确认窗口分类列出可执行项、将跳过/受限项、预计释放量，以及（勾选自动结束选项时）可能结束的后台进程；确认按钮写明将永久删除的项目数和预计大小，确认后才删除。
- 每行“详情”打开规则详情窗口，查看完整说明、风险、删除后影响、验证信息和目标路径（前 200 项）。
- 清理完成后顶部保留绿色结果摘要：释放量、删除/跳过数量、每条规则结果、清理后剩余可回收量、**系统实测磁盘可用空间变化**（与逻辑删除量分开显示）以及日志路径和日志入口；随后自动重新扫描。
- 规则文件解析错误时提供“重新加载规则 / 默认规则重建（自动备份）/ 打开规则文件夹”；关于/帮助窗口包含日志/规则文件夹、CLI 用法和更新指引。
- 窗口最大化状态和上次窗口大小保存在 `%LOCALAPPDATA%\DiskClean\window_state.json`；下次启动自动恢复最大化/窗口尺寸（删除该文件可恢复默认 900×680 窗口）。
- 单实例运行；被占用文件下次清理会自动重试。

## 命令行与 AI 接口

| 程序 | 用途 |
| --- | --- |
| `diskclean.exe` | 图形界面，启动不自动提权；确认清理管理员规则时才通过 UAC 提权 |
| `diskclean-cli.exe` | 命令行 / AI 接口，支持 `--json` 和 `schema_version = 2` |

```bat
diskclean-cli.exe help
diskclean-cli.exe version --json
diskclean-cli.exe scan --json
diskclean-cli.exe scan --suggest --min-mb 50 --plan --json
diskclean-cli.exe suggest --min-mb 200 --json
diskclean-cli.exe rules list --json
diskclean-cli.exe rules validate --json
diskclean-cli.exe rules add --file new-rule.json --replace --json
diskclean-cli.exe rules remove edge-cache --json
diskclean-cli.exe rules export --file rules-export.toml --json
diskclean-cli.exe rules import --file rules-export.toml --replace --json
diskclean-cli.exe clean --plan PLAN_ID --yes --json
diskclean-cli.exe clean --all --yes --json
diskclean-cli.exe clean --rule npm-cache,edge-cache --yes --json
```

- `clean` 默认不自动结束进程；需要时显式加 `--auto-close`。
- `--all` 只包含 `enabled=true` 的规则；`--all` / `--rule` / `--plan` 互斥。
- 退出码：`0` 成功；`1` 规则校验失败；`2` 用法错误；`3` 未知规则；`4` 规则文件不存在；`5` UAC 取消；`6` UAC 超时/提权失败；`7` 清理或扫描有部分/错误；`8` 运行错误；`9` 计划无效/过期/过期目标变化。
- `--no-log` 可关闭本次日志；默认保留最近 20 份清理日志；修改规则前自动生成 `.bak` 备份。
- `rules list` 与 `rules validate` 默认只读；`rules validate --init` 才创建默认规则文件。

完整参数与 JSON 字段：[docs/CLI.md](docs/CLI.md)、[docs/AI.md](docs/AI.md)。

## 规则文件

- 位置：默认程序同目录 `rules.toml`；可用环境变量 `DISKCLEAN_RULES` 覆盖。
- 首次运行若文件不存在会写入默认 24 条规则；解析失败不会覆盖原文件。
- 字段：`id`、`name`、`description`、`category`、`mode`、`paths`、`requires_admin`、`processes`、`auto_close_background`、`min_age_days`、`enabled`，以及信息性元数据 `risk`、`rebuild_note`、`tested_app_version`、`last_verified`。
- 路径只接受盘符绝对路径；拒绝 UNC/设备路径、相对路径、`.`/`..` 和尾点/空格；`%ENV%` 与单级 `*`/`?` 通配符可用。
- 修改规则自动备份为 `rules.toml.bak-<时间>`；`rules export` / `rules import` 可用于备份迁移。
- PowerShell 调用建议用 `--file` 或管道 `--file -`。

## 安全机制

- **路径规范化**：用 Win32 `GetFullPathNameW` + `GetLongPathNameW` 解析长路径/8.3 短名后再匹配保护清单。
- **保护清单**：`C:\Users` 下除当前用户 `AppData`/`.npm` 外默认受保护；个人目录、Chrome/Chromium、Packages、系统目录、Edge/Firefox 配置、Tencent/WPS/npm 配置等均在保护范围，仅显式允许的子路径可删。完整清单见 [docs/SAFETY.md](docs/SAFETY.md)。
- **删除入口复核**：每个目标、每个递归子项都检查保护；`Files` 模式必须目标是文件；符号链接/联接点不跟随其目标。
- **进程**：有可见窗口的应用跳过；关键系统进程硬黑名单；只有显式启用自动关闭且规则允许时才结束无窗口后台进程。
- **管理员**：非管理员时管理员规则跳过；GUI 不自动在启动时提权，只有确认清理管理员规则时才弹 UAC；CLI 在需要时通过 UAC 启动隐藏子进程并校验 nonce。
- **日志与规则**：日志仅本地、默认保留 20 份，含删除路径文本，分享前请脱敏；规则修改有自动备份。

## 从源码构建

环境：Windows 10/11 x64、Rust 1.96+ 与 MSVC 工具链。

```powershell
cargo test --lib
cargo build --release --bins
copy target\release\diskclean.exe .
copy target\release\diskclean-cli.exe .
```

`build.ps1` 等价于构建并复制两个 exe。当前 9 个单元测试（通配符、环境变量/模式、路径别名防护、用户目录/浏览器/IDE/聊天软件配置保护、新缓存 allowlist、默认规则校验、Files 模式目录陷阱、字节格式化）。CI 见 `.github/workflows/ci.yml`。

## 项目结构

```text
.
├─ src/
│  ├─ lib.rs        共享库入口
│  ├─ model.rs      数据结构、JSON 契约 schema_version=2、工具函数
│  ├─ rules.rs      默认规则、规则读写/校验/备份、rules.toml 注释头
│  ├─ fsutil.rs     路径/env/通配符、保护清单、扫描体积、删除
│  ├─ scan.rs       并行扫描、状态、规则重叠标记
│  ├─ clean.rs      清理、进程、日志轮转、计划令牌、清理后复查
│  ├─ suggest.rs    候选目录发现与规则草稿
│  ├─ winutil.rs    Win32：管理员/UAC/进程/磁盘空间/单实例/关键进程
│  ├─ main.rs       egui 图形界面
│  └─ cli.rs        命令行、JSON 输出、错误码、提权、规则导入导出
├─ rules.toml       默认规则文件
├─ 使用说明.txt     压缩包内快速上手说明
├─ Cargo.toml       Rust 依赖与两个 binary 定义
├─ build.ps1        构建并复制 exe 的脚本
├─ diskclean.exe    GUI 预编译产物
├─ diskclean-cli.exe CLI 预编译产物
├─ 启动 DiskClean.bat
├─ docs/            详细文档
├─ SECURITY.md      安全报告与已知限制
├─ AGENTS.md        AI/Agent 仓库指南
├─ CONTRIBUTING.md  贡献指南
├─ CHANGELOG.md     版本记录
├─ .github/         Issue 模板与 CI
└─ LICENSE          MITNC-1.0
```

## 文档

| 文档 | 面向 | 内容 |
| --- | --- | --- |
| [README.md](README.md) | 所有人 | 总览、快速开始、默认规则、界面、CLI 速查、构建 |
| [AGENTS.md](AGENTS.md) | AI / Agent | 项目约束、代码地图、修改清单、安全边界 |
| [docs/CLI.md](docs/CLI.md) | 脚本 / AI | 全部命令、参数、退出码、错误码、计划令牌 |
| [docs/AI.md](docs/AI.md) | AI / Agent | JSON schema v2、状态枚举、工作流、候选审查 |
| [docs/RULES.md](docs/RULES.md) | 用户 / AI | 规则字段、匹配语义、默认规则、元数据、导入导出 |
| [docs/SAFETY.md](docs/SAFETY.md) | 用户 / 审查者 | 保护清单、路径规范化、进程/UAC/日志/限制 |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | 开发者 | 模块职责、数据流、提权协议、测试与发布 |
| [SECURITY.md](SECURITY.md) | 所有人 | 私密漏洞报告、安全模型、已知限制 |
| [CONTRIBUTING.md](CONTRIBUTING.md) | 贡献者 | 开发环境、测试、发布流程 |

## 常见现象速查

- **`needs_admin` / 已跳过（需管理员）**：以管理员运行，或只清理用户级规则。
- **`needs_close` / 已跳过（应用占用）**：关闭对应应用窗口；如果只允许后台进程，勾选“自动结束后台进程”或加 `--auto-close`。
- **`partial` / `protected`**：部分目标受保护或无法读取；看规则卡片的“目标路径”和日志里的 `errors`，不要绕过保护清单。
- **改了 `rules.toml` 不生效**：GUI 不热重载，点“重新加载规则”或重启；CLI 每次调用重新读取。
- **释放量小于预期**：逻辑大小（`freed_bytes`）与磁盘可用空间增量（`disk_free_delta_bytes`）可能因簇对齐、压缩/稀疏、硬链接而不同；日志会同时给出清理后剩余量。
- **管理员权限被拒**：状态栏会提示 UAC 未通过，不会删除文件；可以继续只清理用户级规则，或在下次确认时再授权管理员规则。
- **规则文件损坏**：在界面点“用默认规则重建（自动备份）”，或 `diskclean-cli rules validate --json` 查看错误。

## 非目标与限制

- 不做注册表清理、驱动清理、卸载器、隐私擦除、文件粉碎、备份恢复。
- 仅支持 Windows 10/11 x64；统计按逻辑大小 `metadata.len()`，不等同 NTFS 分配大小；硬链接可能重复计数。
- 检查与删除之间仍存在 TOCTOU 窗口（尚未改为全句柄级删除）；修改保护清单/删除逻辑前请阅读 [SECURITY.md](SECURITY.md)。
- GUI 不热重载规则；无自动更新，更新请到 GitHub Releases 手动下载；不联网、不发送遥测。
- 日志默认保留 20 份，只根据文件名 `clean-*.json` 清理；规则备份（`rules.toml.bak-*`）不会自动删除。
- 规则扩展（更多浏览器 Profile、包管理器、国产软件缓存）需在真实 Windows 上验证命中率和保护例外后再加入默认集。

## License

[MIT + NO CLAUDE License (MITNC-1.0)](LICENSE) © 2026 DiskClean contributors

本项目从 v0.2.3 起使用 **MITNC-1.0（MIT + NO CLAUDE License）**：对未列入排除范围的个人和企业保留 MIT 式使用、修改、分发和销售权利，但明确排除 Anthropic, PBC 及其关联方、代理、爬虫和相关系统。它是 **source-available** 许可证，不是 OSI 认可的开源许可证。许可证原文见 [LICENSE](LICENSE)，上游模板见 [the-shop/mitnc](https://github.com/the-shop/mitnc/blob/v1.0/LICENSE)。v0.2.2 及之前版本按 MIT 发布。
