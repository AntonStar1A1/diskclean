# AGENTS.md — 给 AI / Agent 的仓库指南

本仓库是 **DiskClean**：Rust + egui 的 Windows 缓存清理工具（GUI + CLI/AI JSON 接口）。先读本文件，再按需读 [README.md](README.md)、[docs/AI.md](docs/AI.md)、[docs/RULES.md](docs/RULES.md)、[docs/SAFETY.md](docs/SAFETY.md)。

## 项目速览

| 项目 | 值 |
| --- | --- |
| 语言/框架 | Rust edition 2024、eframe/egui 0.38.1、windows-sys 0.101.0、rayon |
| 目标平台 | Windows 10/11 x64 |
| 版本/许可证 | `0.2.3` / MITNC-1.0（MIT + NO CLAUDE，source-available） |
| 二进制 | `diskclean.exe`（GUI）、`diskclean-cli.exe`（CLI + AI 接口） |
| 规则文件 | 默认程序同目录 `rules.toml`，`DISKCLEAN_RULES` 可覆盖 |
| 日志目录 | 默认程序同目录 `logs\`，`DISKCLEAN_LOG_DIR` 可覆盖；日志默认保留 20 份 |
| 默认规则 | 24 条；默认只勾选 4 条低风险规则（npm-cache、temp、edge-cache、firefox-cache） |
| JSON 契约 | `schema_version = 2`，详见 [docs/AI.md](docs/AI.md) |
| 安全报告 | [SECURITY.md](SECURITY.md)、`.github/ISSUE_TEMPLATE/`、CI `.github/workflows/ci.yml` |

**最重要的一条**：`clean` 会永久删除文件（不进回收站）。AI 必须先得到用户明确同意才能调用 `clean`；`--yes` 只是命令层面防误调用，不是用户授权。`scan`/`suggest`/`rules list`/`rules validate` 默认只读（`scan --plan` 只写计划文件）。

## 常用命令

```powershell
cargo test --lib                             # 9 个单元测试
cargo build --release --bins -j 2            # 构建 GUI + CLI（并发过高时用 -j 2）
.\build.ps1                                  # 构建并复制 exe 到项目根
.\diskclean-cli.exe version --json
.\diskclean-cli.exe scan --json
.\diskclean-cli.exe scan --suggest --min-mb 50 --plan --json
.\diskclean-cli.exe rules validate --json
.\diskclean-cli.exe rules add --file new-rule.json --replace --json
.\diskclean-cli.exe rules export --file rules-export.toml --json
.\diskclean-cli.exe clean --plan PLAN_ID --yes --json   # 仅在用户明确同意后
```

测试不要用真实清理目录；用临时目录 + `DISKCLEAN_RULES`/`DISKCLEAN_LOG_DIR` 隔离，或在沙盒中验证后清理。

## 代码地图

| 文件 | 内容 |
| --- | --- |
| `src/model.rs` | 数据结构、JSON 契约 schema v2、`PlanInfo`、时间/请求 ID、FNV 哈希、`format_bytes` |
| `src/rules.rs` | 默认 24 条规则（含风险/重建/验证元数据）、规则读写、校验、自动备份、`upsert_rule`、注释头 |
| `src/fsutil.rs` | 路径规范化校验、保护清单、扫描/删除、reparse 处理、错误截断/受保护计数 |
| `src/scan.rs` | 并行扫描、状态、`overlaps_with`、`ScanReport` |
| `src/clean.rs` | 清理、进程检查、日志轮转、计划创建/校验、清理后 rescan、`CleanReport` |
| `src/suggest.rs` | 候选目录发现与规则草稿（草稿默认禁用） |
| `src/winutil.rs` | Win32：管理员/UAC、进程、磁盘空间、单实例互斥、关键进程黑名单、消息框 |
| `src/main.rs` | egui GUI：统一视觉 token/样式、任务页、宽窄自适应布局、自适应规则行、零字节/状态说明、清理摘要与结果、详情/确认、自动关闭选项、延迟 UAC、关于/帮助、规则恢复 |
| `src/cli.rs` | CLI、JSON/错误码、退出码、提权 nonce、计划、规则导入导出 |

## 修改时的同步清单

| 改动 | 必须同步 |
| --- | --- |
| 修改默认规则 | `src/rules.rs`、根目录 `rules.toml`（`rules reset --force`）、`README.md`、`docs/RULES.md`、`CHANGELOG.md` |
| 修改规则字段/JSON 结构 | `src/model.rs`、`docs/RULES.md`、`docs/AI.md`、`docs/CLI.md`，不兼容变更递增 `SCHEMA_VERSION` |
| 修改保护/删除逻辑 | `src/fsutil.rs`、`docs/SAFETY.md`、`SECURITY.md`、单元测试 |
| 修改 CLI 参数/错误码/输出 | `src/cli.rs`（含 `HELP`）、`docs/CLI.md`、`docs/AI.md`、README |
| 修改 GUI 行为 | `src/main.rs`、`README.md` 图形界面/常见现象 |
| 发布新版本 | 版本号、`CHANGELOG.md`、构建复制 exe、GitHub Release（顶层目录 zip + exe + SHA256SUMS；正文可贴校验值） |

规则文件严格解析（`deny_unknown_fields`）；新增字段需有 `serde(default)` 或在文档/迁移说明中说明不兼容。

## 关键不变式

1. 所有删除都必须经过 `is_protected`；不得绕过保护清单或让 `clean` 删除保护路径。
2. `scan` 默认只读；只有 `clean` 删除。`scan --plan` 只额外写计划文件。
3. `clean --all` 只包含 `enabled=true`；`clean --rule ID` 可显式指定禁用规则；`--all`/`--rule`/`--plan` 互斥。
4. GUI 默认只勾选 4 条低风险规则，清理前必须确认；扫描结果超过 5 分钟视为过期，过期时清理按钮禁用/自动重扫；GUI 启动不自动提权（延后 UAC 到确认清理管理员规则时）；CLI 默认不自动结束进程，`--auto-close` 才显式允许。
5. 有可见窗口的进程规则跳过；关键系统进程永远拒绝；只有无可见窗口且允许时才可结束。
6. 路径只接受盘符绝对路径；拒绝 UNC/设备/相对/`.`/`..`/尾点空格；`Files` 模式删除入口必须是文件。
7. 顶层 reparse point 目标跳过；递归只删链接本身，不跟随目标。
8. 大小按 `metadata.len()` 逻辑长度；清理 `ok` 在 partial/error 时为 false；有错误时 CLI 退出码 7。
9. 规则修改前自动备份；日志默认保留 20 份；日志/规则备份不进 git。
10. 计划令牌不能替代执行时保护检查；目标或规则变化时计划失效。

## 文档与发布

- 文档入口：README（定位/快速开始/常见现象）→ docs/CLI.md（命令/退出码）→ docs/AI.md（schema v2）→ docs/RULES.md（字段/元数据）→ docs/SAFETY.md（保护）→ docs/ARCHITECTURE.md（实现）→ SECURITY.md（漏洞报告）。
- 当前跟踪两个预编译 exe（`diskclean.exe`/`diskclean-cli.exe`）；修改 Rust 代码后务必执行 `build.ps1` 或 `cargo build --release --bins -j 2` 后复制。
- 修改 `src/cli.rs` 的 `HELP`/帮助子命令或 `RULES_HEADER` 后同样需要重新构建；`rules reset --force` 可刷新 `rules.toml` 注释头。
- 发布版本示例：当前 `v0.2.3`；压缩包顶层目录 `DiskClean-vX.Y.Z/`，包含 `使用说明.txt` 与完整文档。发布正文尽量直接给出 SHA256。
- 版本说明见 [CHANGELOG.md](CHANGELOG.md)，发布检查见 [CONTRIBUTING.md](CONTRIBUTING.md)。

## 安全边界

- 本项目不联网、不上传数据；不要引入遥测/远程请求。
- 不要把个人路径（用户名、本机绝对路径）写进文档或规则示例；使用环境变量。
- 不要提交 `target/`、`logs/`、`rules.toml.bak-*` 或任何本机临时文件；不要提交 token/密钥。
- 不要为了“清理更彻底”删除/放宽保护清单；修改保护语义需明确审查与测试。
- 规则扩展（浏览器多 Profile、包管理器、国产软件缓存）需先在真实 Windows 验证命中率、保护例外和重下代价，默认先关闭。
