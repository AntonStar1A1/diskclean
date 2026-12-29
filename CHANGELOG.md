# Changelog

本项目遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/) 的风格，版本号使用语义化版本（`MAJOR.MINOR.PATCH`）。

## [Unreleased]

（暂无）

## [0.2.3] - 2026-12-29

### 许可证

- 项目许可证从 MIT 改为 **MITNC-1.0（MIT + NO CLAUDE License）**：对非排除方保留 MIT 式使用、修改、分发和销售权利；明确排除 Anthropic, PBC 及其关联方、代理、爬虫和相关系统。
- MITNC-1.0 是 source-available 许可证，不是 OSI 认可的开源许可证；许可证原文已替换为 MITNC-1.0，并在 README/AGENTS/使用说明中同步说明。
- Cargo 元数据改用 `license-file = "LICENSE"`，不再声明 `license = "MIT"`。
- **v0.2.2 及之前版本仍按 MIT 发布**；v0.2.2 已发布的附件和副本继续适用其 MIT 授权。从 v0.2.3 起的新版本适用 MITNC-1.0。

## [0.2.2] - 2026-12-29

### GUI 视觉重构

- 主窗口改为浅灰背景、白色内容面板、蓝绿色主操作色；内容最大宽度并居中；宽窗口采用规则列表 + 右侧清理摘要，窄窗口上下堆叠。
- 统一字号、间距、圆角、状态色与按钮高度；规则行改为自适应布局，名称/说明自然换行，大小右对齐，状态独立显示，不再依赖固定列宽或截断提示。
- 零字节规则显示灰色“当前无可清理内容”；需管理员、需关闭应用、部分失败、跳过较新等状态增加白话说明和下一步操作。
- 自动结束后台进程移入“高级设置”并解释影响；主按钮显示预计释放量；确认按钮写明将永久删除的项目数和预计大小。
- 清理结果将逻辑删除量、跳过数、剩余可回收量和系统实测磁盘可用空间变化分开显示，并保留日志入口。
- 修复需要管理员权限的规则清理时，子进程已返回报告但其中部分规则标记为 `partial`/`error` 时被误判为“管理员清理失败”的问题；现在区分提权子进程成功与清理报告自身的部分失败，并在结果面板用橙色“清理完成（部分失败）”+ 每规则原因显示。
- 记住窗口状态：最大化状态和上次窗口尺寸保存到 `%LOCALAPPDATA%\DiskClean\window_state.json`，下次启动自动恢复；不再每次回到固定的 900×680 窗口化状态。
- 新增 14 条默认关闭的缓存规则：Chrome/Brave/Vivaldi/Opera、Discord/Slack、微信内置 WebView、VS Code、JetBrains IDE、Cargo、pnpm、pip/uv、DirectX/NVIDIA 着色器缓存、Windows 交付优化缓存；并同步保护清单与 allowlist。
- 默认规则仍只勾选 4 条低风险项；新规则需用户显式勾选或 `--rule`；本机未安装的软件路径来自公开文档，启用前应先用 `scan --rule <id>` 复核。
- “更多项目”展开后增加“全选更多项目 / 全不选”按钮和已选计数；只切换更多项目，不改变默认低风险项的勾选状态。
- 清理过程改为结构化任务状态：`Idle / Scanning / Cleaning / VerifyingAfterClean`；只有空闲且扫描确实过期时才显示过期警告，清理、复查和扫描期间不再误报。
- 页面顶部新增进行中区域：spinner、当前阶段、已用时间；清理时显示规则进度“正在处理：规则名 · 已完成 X / N 项”和按规则数计算的进度条，不伪造文件百分比。
- 增加“正在准备清理 / 等待管理员确认 / 正在清理（管理员权限）/ 正在复查清理结果”等阶段提示；提权子进程通过本地进度文件回传逐规则进度；UAC 取消或清理失败显示明确失败结果，不会卡在进行中。
- 清理成功/部分完成后自动进入复查；最终结果保留“清理完成 / 部分完成 / 清理失败”、释放量、跳过数和复查结果。
- 安全加固：GUI 提权 helper 现在校验请求/结果/进度文件路径都在本次临时请求目录内，文件名绑定随机 nonce；请求里的进度路径不再被直接信任，校验失败不写入、不清理，避免管理员进程被诱导向任意路径写文件。
- 超时语义修复：UAC 等待与已启动的管理员清理分开处理；清理启动后等待期延长为 6 小时，并通过隐藏子进程检测区分“仍在运行”“已退出未返回结果”“无法确认”，超过 15 分钟不再误报 UAC 超时。
- GUI 行为、规则语义、CLI/JSON 契约与默认清理范围均未改变（本次修复只调整 GUI 与提权结果协议）。

## [0.2.1] - 2026-12-26

### GUI 体验重构

- 主窗口改成任务页：顶部显示上次扫描时间和“重新扫描”，按用途分组；每条规则一行（复选框、名称、预计释放量、中文状态、影响说明），低风险项直接显示，较高风险/默认关闭项收进“更多项目”。
- 主按钮改为“清理已选项目 · 预计释放 X”；扫描结果超过 5 分钟视为过期，清理按钮禁用并提示重新扫描。
- 确认窗口分类列出可执行项、将跳过/受限项、可能结束的后台进程；可执行项为空时不能确认。
- 清理完成后主界面顶部保留绿色结果条：释放量、文件数、跳过数、每条规则结果、清理后剩余量、磁盘可用空间变化和日志路径；随后自动重新扫描。
- 每条规则提供“详情”窗口查看完整说明、风险/重建说明/验证信息和目标路径（前 200 项）；规则行按状态提供“确认后提权 / 我已处理，重扫 / 重扫 / 详情”等下一步按钮。
- 延后 UAC：GUI 启动不再自动请求管理员权限；确认清理需要管理员的规则时才通过 `--elevated-clean` 子进程 + nonce 提权。
- 关于/帮助窗口补充日志、规则文件夹按钮和更新说明；延后 UAC 与任务页布局同步写入 README/AGENTS/docs/使用说明。

## [0.2.0] - 2026-12-26

### 接口与自动化（schema_version = 2）

- 统一 JSON 信封：`command`、`tool_version`、`request_id`、`started_at`（RFC3339）、`duration_ms`、`has_errors`；`ok` 在存在 `error`/`partial` 规则时为 `false`。
- 统一错误对象 `{ok:false, error:{code,message}}` 和稳定退出码（校验/用法/未知规则/规则缺失/UAC/超时/运行错误/计划错误）。
- `version --json`；时间字段改为 RFC3339；日志文件名带毫秒和 PID。
- 新增计划令牌：`scan --plan` 生成 10 分钟有效的 `plan_id`（绑定规则文件哈希和目标摘要），`clean --plan ID --yes` 校验过期/规则/目标变化，变化返回退出码 9。
- 清理报告新增 `disk_free_delta_bytes`、`remaining_bytes`/`remaining_files`（清理后 rescan）、`protected_skipped`、`errors_truncated`、`disk_free_delta_bytes`。
- `scan --rule` 支持逗号/重复参数并校验未知 ID；`--all`/`--rule`/`--plan` 互斥；`rules list`/`validate` 默认只读，`validate --init` 显式创建。
- 提权结果增加 nonce 校验并正确映射失败退出码；UAC 取消/超时区分错误码。

### GUI 体验

- 默认只勾选低风险规则（npm、Temp、Edge、Firefox），其余默认关闭。
- 中文状态文案、风险等级、删除后说明、目标路径预览（可展开，最多前 50 项）。
- 一键清理前弹出确认窗口（规则/预计释放量/将结束的后台进程）；确认后才永久删除。
- “自动结束后台进程”为显式复选框，默认关闭；清理后结果显示释放量、跳过文件、磁盘空间变化、剩余可回收量。
- 窗口标题与界面显示版本号；新增关于/帮助窗口、打开日志文件夹、编辑规则入口。
- 规则文件解析错误时提供重新加载、默认规则重建（自动备份）、打开规则文件夹。
- UAC 被拒后可选择非管理员模式继续；单实例 mutex 防止重复启动；扫描超过 5 分钟提示过期；外层滚动修复最小窗口布局。

### 规则与安全

- 默认规则增加 `risk`、`rebuild_note`、`tested_app_version`、`last_verified`；`electron-updater`、`install-staging`、`temp` 增加 1 天年龄门槛；`playwright` 默认关闭。
- 规则路径校验（`rules add`/`rules validate`）拒绝危险路径与受保护路径；拒绝关键系统进程名。
- 规则修改前自动备份 `rules.toml.bak-<时间>`；新增 `rules export`/`rules import`。
- 清理日志默认保留最近 20 份；新增 `clean --no-log`；规则备份/日志不进入 git。
- 进程快照每条规则重新获取；关键系统进程硬黑名单；默认不自动结束后台进程（显式 `--auto-close`/GUI 复选框）。
- 规则目标重叠通过 `RuleScan.overlaps_with` 标出；`DelStats` 错误列表截断数量在 `errors_truncated` 记录。
- 新增 `SECURITY.md`、GitHub Issue 模板、CI workflow；文档全面更新（README、AGENTS、CLI/AI/RULES/SAFETY/ARCHITECTURE、使用说明）。

### 说明

- 规则扩展（更多浏览器 Profile、包管理器、国产软件窄缓存）留待真实 Windows 验证后加入，默认建议关闭；TOCTOU 句柄级删除仍列为已知限制。

## [0.1.2] - 2026-12-26

### 安全与正确性

- 路径保护加固：拒绝 `.`/`..`、尾随点/空格、UNC/设备路径、相对路径；保护匹配使用 `GetFullPathNameW` + `GetLongPathNameW` 规范化后的路径。
- 扩大保护范围：`C:\Users`、当前用户非 AppData 目录、Chrome/Chromium User Data、`%LOCALAPPDATA%\Packages`、Microsoft/Mozilla/Code 配置等。
- 规则校验（`rules add` / `rules validate`）拒绝危险路径和受保护路径。
- `Files` 模式删除入口再次校验目标必须是文件，避免同名目录被递归删除。
- `format_scan_text` 修正重复使用 `total_bytes` 的汇总 bug；`error_count` 不再重复计数。
- `scan --rule` 支持逗号分隔并校验未知 ID；`clean --all` 与 `--rule` 互斥。
- `rules list` / `rules validate` 默认只读，支持 `validate --init` 显式初始化。
- 提权结果校验 `ok`，失败时返回非零退出码。
- 清理日志文件名带毫秒和 PID，避免同秒覆盖。
- 新增路径别名、用户目录保护、Files 模式目录陷阱等单元测试（共 7 个）。

## [0.1.1] - 2026-12-26

### 文档

- 重写 `README.md`，补充快速开始、默认规则表、图形界面、CLI/AI 速查、文档索引和限制说明。
- 新增 `AGENTS.md`（AI/Agent 仓库指南）、`CONTRIBUTING.md`、`CHANGELOG.md`。
- 新增 `docs/CLI.md`、`docs/AI.md`、`docs/RULES.md`、`docs/SAFETY.md`、`docs/ARCHITECTURE.md`。

### 清理

- 删除未被使用的内部函数 `scan::disk_of`、`winutil::disk_info_for` 和无用字段 `DelStats::skipped_dirs`。
- 移除 `suggest::suggest_and_report` 上多余的 `#[allow(dead_code)]` 标记。
- `.gitignore` 改为忽略整个 `logs/` 目录。
- 同步 `src/cli.rs` 帮助文本和 `rules.toml` 注释头，使其与文档一致。

### 构建

- 重新构建并更新根目录 `diskclean.exe`、`diskclean-cli.exe`；`v0.1.1` 发布包附带完整文档。

## [0.1.0] - 2026-12-26

### Added

- Rust + egui 图形界面：10 条内置清理规则、自动扫描、规则勾选/全选、一键清理、清理后自动重扫。
- 命令行 / AI 接口 `diskclean-cli.exe`：`scan`、`suggest`、`clean`、`rules list/path/validate/add/remove/reset`，支持 `--json`。
- 候选目录发现（`scan --suggest` / `suggest`）：返回候选路径、大小、覆盖情况、保护标记和规则草稿。
- 规则文件 `rules.toml`：`%ENV%` 环境变量、单级通配符、`dir`/`contents`/`files` 模式、进程检查、年龄限制、管理员标记。
- 安全机制：保护路径白名单、reparse point 不跟随、占用文件跳过、可见窗口进程不关闭、UAC 提权。
- 清理日志 `logs/clean-YYYYMMDD-HHMMSS.json`。
- 4 个单元测试（通配符、环境变量/模式、路径保护、字节格式化）。

### 默认规则

`npm-cache`、`electron-updater`、`install-staging`、`edge-cache`、`firefox-cache`、`playwright`、`temp`、`wechat-logs`、`wps-addons`、`programdata`。

[Unreleased]: https://github.com/AntonStar1A1/diskclean/compare/v0.2.3...HEAD
[0.2.3]: https://github.com/AntonStar1A1/diskclean/releases/tag/v0.2.3
[0.2.2]: https://github.com/AntonStar1A1/diskclean/releases/tag/v0.2.2
[0.2.1]: https://github.com/AntonStar1A1/diskclean/releases/tag/v0.2.1
[0.2.0]: https://github.com/AntonStar1A1/diskclean/releases/tag/v0.2.0
[0.1.2]: https://github.com/AntonStar1A1/diskclean/releases/tag/v0.1.2
[0.1.1]: https://github.com/AntonStar1A1/diskclean/releases/tag/v0.1.1
[0.1.0]: https://github.com/AntonStar1A1/diskclean/releases/tag/v0.1.0
