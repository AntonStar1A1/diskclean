# 贡献指南

欢迎提交 issue、规则建议或 PR。请在修改前先看 [AGENTS.md](AGENTS.md)、[docs/RULES.md](docs/RULES.md) 和 [docs/SAFETY.md](docs/SAFETY.md)。

## 开发环境

- Windows 10/11 x64
- Rust 1.96+（本仓库在 Rust 1.96.1、MSVC 工具链上构建）
- 不需要 Node / Python / .NET SDK

```powershell
cargo test
cargo build --release --bins
.\build.ps1   # 构建并复制 diskclean.exe / diskclean-cli.exe 到项目根
```

说明：`build.ps1` 会把 `target\release\*.exe` 复制到项目根；仓库目前跟踪这两个预编译 exe，因此修改 Rust 代码后请同步复制，保持源码与产物一致。

## 提交行为约定

- 不要提交 `target/`、`logs/` 或本机临时文件/个人路径。
- 文档使用中文，代码标识符/JSON 字段用英文；更新用户可见行为时同步更新 README 与 `docs/`。
- 规则 ID 用 ASCII 小写 + `-`（如 `my-app-cache`），唯一且稳定。
- 新增或修改规则时同时更新：`src/rules.rs`、`rules.toml`、`README.md` 规则表、`docs/RULES.md`、`CHANGELOG.md`。
- 修改清理/保护逻辑时必须有对应单元测试，并在临时目录做扫描/清理沙盒验证；不要用真实个人目录测试删除。
- 不要在未获用户明确同意时运行 `clean --all --yes`。

## 测试清单

```powershell
cargo test
cargo build --release --bins

# 只读冒烟
.\diskclean-cli.exe rules validate --json
.\diskclean-cli.exe scan --json

# 规则增删改（用临时规则文件更安全）
$env:DISKCLEAN_RULES = "$env:TEMP\diskclean-rules-test.toml"
.\diskclean-cli.exe rules reset --force --json
.\diskclean-cli.exe rules add --file rule.json --replace --json
.\diskclean-cli.exe rules remove my-rule --json
Remove-Item Env:DISKCLEAN_RULES
```

GUI 验证：`.\diskclean.exe --no-elevate`（仅测试模式，跳过管理员规则），确认窗口、中文显示、自动扫描和规则勾选正常。

## 文档与发布流程

1. 更新 `CHANGELOG.md` 的 `Unreleased`（或新版本小节）。
2. 更新 `Cargo.toml` 版本号（如发布新版本）和文档中的版本引用。
3. `cargo test` + `cargo build --release --bins` + `.\build.ps1`。
4. 提交并推送：`git add -A && git commit -m "..." && git push`。
5. 打 tag 并创建 GitHub Release，附件包含：
   - `diskclean-vX.Y.Z-windows-x64.zip`（GUI、CLI、`rules.toml`、README、LICENSE、启动脚本、截图）
   - `diskclean.exe`、`diskclean-cli.exe`
   - `diskclean-vX.Y.Z-SHA256SUMS.txt`
6. 发布说明中写明新功能、破坏性变更（如有）和校验方法。

当前发布示例：`v0.1.2`（标签和 Release 已存在）。

## Issue / PR 建议包含

- 复现步骤与期望行为
- 使用的 Windows 版本、Rust 版本
- 规则 ID 或新增规则的路径模式（不要贴个人敏感路径）
- 是否涉及管理员权限 / 应用正在运行
- 相关 `scan --json` / `clean --json` 输出片段（脱敏后）
