# Changelog

本项目遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/) 的风格，版本号使用语义化版本（`MAJOR.MINOR.PATCH`）。

## [Unreleased]

（暂无）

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

[Unreleased]: https://github.com/AntonStar1A1/diskclean/compare/v0.1.2...HEAD
[0.1.2]: https://github.com/AntonStar1A1/diskclean/releases/tag/v0.1.2
[0.1.1]: https://github.com/AntonStar1A1/diskclean/releases/tag/v0.1.1
[0.1.0]: https://github.com/AntonStar1A1/diskclean/releases/tag/v0.1.0
