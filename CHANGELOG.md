# Changelog

本项目遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/) 的风格，版本号使用语义化版本（`MAJOR.MINOR.PATCH`）。

## [Unreleased]

（暂无）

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

[Unreleased]: https://github.com/AntonStar1A1/diskclean/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/AntonStar1A1/diskclean/releases/tag/v0.2.0
[0.1.2]: https://github.com/AntonStar1A1/diskclean/releases/tag/v0.1.2
[0.1.1]: https://github.com/AntonStar1A1/diskclean/releases/tag/v0.1.1
[0.1.0]: https://github.com/AntonStar1A1/diskclean/releases/tag/v0.1.0
