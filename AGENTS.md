# AGENTS.md — 给 AI / Agent 的仓库指南

本仓库是 **DiskClean**：Rust + egui 的 Windows 磁盘缓存清理工具（GUI + CLI/AI JSON 接口）。请先读本文件，再按需读 [README.md](README.md)、[docs/AI.md](docs/AI.md)、[docs/RULES.md](docs/RULES.md)、[docs/SAFETY.md](docs/SAFETY.md)。

## 项目速览

| 项目 | 值 |
| --- | --- |
| 语言/框架 | Rust edition 2024、eframe/egui 0.38.1、windows-sys 0.101.0、rayon |
| 目标平台 | Windows 10/11 x64 |
| 版本/许可证 | `0.1.0` / MIT |
| 二进制 | `diskclean.exe`（GUI）、`diskclean-cli.exe`（CLI + AI 接口） |
| 规则文件 | 默认程序同目录 `rules.toml`，环境变量 `DISKCLEAN_RULES` 可覆盖 |
| 日志目录 | 默认程序同目录 `logs\`，环境变量 `DISKCLEAN_LOG_DIR` 可覆盖 |
| 默认规则 | 10 条，全部 `enabled = true` |
| JSON 契约 | `schema_version = 1`，详见 [docs/AI.md](docs/AI.md) |

**最重要的一条**：`clean` 会永久删除文件（不进回收站）。AI 必须先得到用户明确同意才能调用 `clean`；`--yes` 只是命令层面防止误调用，不是用户授权。`scan`、`suggest`、`rules list`、`rules validate` 是只读的。

## 常用命令

```powershell
cargo test                                   # 单元测试（当前 4 个）
cargo build --release --bins                 # 构建 GUI + CLI
.\build.ps1                                  # 构建并复制 exe 到项目根
.\diskclean-cli.exe scan --json              # 只读扫描
.\diskclean-cli.exe scan --suggest --min-mb 50 --json
.\diskclean-cli.exe rules validate --json
.\diskclean-cli.exe rules add --file new-rule.json --replace --json
.\diskclean-cli.exe clean --all --yes --json # 仅在用户明确同意后运行
```

测试注意事项：不要用真实清理目录做测试；用临时目录 + `DISKCLEAN_RULES` / `DISKCLEAN_LOG_DIR` 隔离，或在沙盒中验证后清理。

## 代码地图

| 文件 | 内容 |
| --- | --- |
| `src/model.rs` | 数据结构、JSON 输出结构、`SCHEMA_VERSION`、`format_bytes` |
| `src/rules.rs` | 内置 10 条默认规则、`rules.toml` 读写、校验、`upsert_rule`、规则文件注释头 |
| `src/fsutil.rs` | env/通配符/路径展开、保护清单 `protect_specs`、`is_protected`、体积统计、删除与 reparse 处理 |
| `src/scan.rs` | 规则并行扫描、状态判断、`ScanReport` |
| `src/clean.rs` | 清理、进程处理、日志、`CleanReport` |
| `src/suggest.rs` | 候选目录发现、`suggested_rule` 草稿 |
| `src/winutil.rs` | Win32 封装：管理员检测、UAC、进程、磁盘空间 |
| `src/main.rs` | egui GUI |
| `src/cli.rs` | CLI 参数、JSON/文本输出、提权请求-结果流程 |

## 修改规则/功能时的同步清单

| 改动 | 必须同步 |
| --- | --- |
| 修改默认规则（`src/rules.rs::default_rules`） | 根目录 `rules.toml`（可用 `diskclean-cli rules reset --force` 生成）、[README.md](README.md) 规则表、[docs/RULES.md](docs/RULES.md)、`CHANGELOG.md` |
| 修改规则字段/JSON 结构 | `src/model.rs`、[docs/RULES.md](docs/RULES.md)、[docs/AI.md](docs/AI.md)、必要时递增 `SCHEMA_VERSION` |
| 修改保护清单/删除逻辑 | `src/fsutil.rs`、[docs/SAFETY.md](docs/SAFETY.md)、相关单元测试（保护路径、reparse、删除语义） |
| 修改 CLI 参数/输出 | `src/cli.rs`（含 `HELP`）、[docs/CLI.md](docs/CLI.md)、[docs/AI.md](docs/AI.md)、README 命令示例 |
| 修改 `suggest` 行为或字段 | `src/suggest.rs`、[docs/AI.md](docs/AI.md)（Candidate 说明）、[docs/CLI.md](docs/CLI.md) |
| 修改 GUI 行为 | `src/main.rs`；如用户可见行为变化，更新 README 的图形界面/限制说明 |
| 发布新版本 | 更新版本号/CHANGELOG、构建并复制 exe、GitHub Release 附件（zip + 两个 exe + SHA256SUMS） |

规则文件严格解析（`deny_unknown_fields`）；新增字段前先确认是否真的需要（破坏兼容需升 schema 版本）。

## 关键不变式

1. 所有删除都必须经过 `is_protected`；不得绕过保护清单或让 `clean` 删除保护路径。
2. `scan` / `suggest` 绝不修改用户文件（只读）；只有 `clean` 删除。
3. `clean --all` 仅包含 `enabled=true` 的规则；`clean --rule ID` 可显式指定禁用规则。
4. 有可见窗口的应用相关规则必须跳过；只有无可见窗口且 `auto_close_background=true` 才能结束后台进程。
5. 顶层 reparse point 目标跳过；递归删除时只删链接本身，不跟随其目标。
6. 大小按 `metadata.len()` 逻辑长度统计，不是 NTFS 分配大小。
7. `freed_bytes` 是成功删除文件的逻辑长度之和；清理部分失败时命令仍返回 0，要看 `rules[].status` / `errors`。
8. 规则不存在时 `load_rules` 会创建默认文件；解析错误不会覆盖原文件。

## 文档与发布

- 文档入口：README（总览/快速开始）→ docs/CLI.md（命令）→ docs/AI.md（JSON 契约和工作流）→ docs/RULES.md（规则字段）→ docs/SAFETY.md（保护语义）→ docs/ARCHITECTURE.md（实现细节）。
- 当前跟踪了两个预编译 exe（`diskclean.exe`、`diskclean-cli.exe`）；修改 Rust 代码后务必执行 `build.ps1`（或 `cargo build --release --bins` 后复制），否则根目录 exe 与源码不一致。
- 修改 `src/cli.rs` 的 `HELP` 或 `RULES_HEADER` 后也要重新构建 exe；`rules reset --force` 可刷新 `rules.toml` 的注释头。
- 发布流程和检查项见 [CONTRIBUTING.md](CONTRIBUTING.md)。

## 安全边界

- 本项目不联网、不上传数据；不要引入遥测或远程请求。
- 不要把个人路径（用户名、本机绝对路径）写进文档或规则示例；使用 `%LOCALAPPDATA%`、`%APPDATA%`、`%USERPROFILE%` 等环境变量。
- 不要提交 `target/`、`logs/` 或任何本机临时文件；不要提交 GitHub token / 密钥。
- 不要为了“让清理更彻底”而删除保护清单；修改保护语义需有明确审查与测试。
