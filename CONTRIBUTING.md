# 贡献指南

欢迎提交 issue、规则建议、Bug 修复或 PR。修改前请阅读 [AGENTS.md](AGENTS.md)、[docs/RULES.md](docs/RULES.md)、[docs/SAFETY.md](docs/SAFETY.md) 和 [SECURITY.md](SECURITY.md)。

## 开发环境

- Windows 10/11 x64
- Rust 1.96+（本仓库在 Rust 1.96.1、MSVC 工具链上构建）
- 不需要 Node / Python / .NET SDK

```powershell
cargo test --lib                          # 当前 9 个单元测试
cargo build --release --bins -j 2         # 构建 GUI + CLI
.\build.ps1                               # 构建并复制两个 exe 到项目根
```

说明：仓库目前跟踪 `diskclean.exe` / `diskclean-cli.exe`；修改 Rust 代码后请同步复制，保持源码与产物一致。CI 在 `.github/workflows/ci.yml` 中运行测试与构建。

## 提交行为约定

- 不要提交 `target/`、`logs/`、`rules.toml.bak-*` 或本机临时文件/个人路径。
- 文档使用中文，代码标识符/JSON 字段用英文；更新用户可见行为时同步更新 README 与 `docs/`，并更新 `CHANGELOG.md`。
- 规则 ID 用 ASCII 小写 + `-`（如 `my-app-cache`），唯一且稳定；新规则默认 `enabled=false`，填写 `risk`、`rebuild_note`、`tested_app_version`、`last_verified`。
- 修改清理/保护逻辑时必须有对应单元测试，并在临时目录做扫描/清理沙盒验证；不要用真实个人目录测试删除。
- 不要在未获用户明确同意时运行 `clean --all --yes`。
- 安全漏洞（保护绕过、误删、提权、关键进程）请走 GitHub Security 私密报告，不要公开漏洞细节；见 [SECURITY.md](SECURITY.md)。

## 测试清单

```powershell
cargo test --lib
cargo build --release --bins -j 2

# 只读冒烟
.\diskclean-cli.exe version --json
.\diskclean-cli.exe rules validate --json
.\diskclean-cli.exe scan --json

# 计划与错误码
.\diskclean-cli.exe scan --plan --json
.\diskclean-cli.exe clean --plan PLAN_ID --yes --json

# 规则增删改/导入导出（用临时规则文件更安全）
$env:DISKCLEAN_RULES = "$env:TEMP\diskclean-rules-test.toml"
.\diskclean-cli.exe rules validate --init --json
.\diskclean-cli.exe rules add --file rule.json --replace --json
.\diskclean-cli.exe rules export --file "$env:TEMP\rules-export.toml" --json
.\diskclean-cli.exe rules import --file "$env:TEMP\rules-export.toml" --replace --json
.\diskclean-cli.exe rules remove my-rule --json
Remove-Item Env:DISKCLEAN_RULES
```

GUI 验证：`.\diskclean.exe --no-elevate`（非管理员测试模式），确认默认安全勾选、目标路径、确认框、关于/帮助、规则错误恢复和中文状态正常。

## 文档与发布流程

1. 更新 `CHANGELOG.md` 的 `Unreleased`/新版本小节。
2. 更新 `Cargo.toml` 版本号及文档中的版本引用。
3. `cargo test --lib` + `cargo build --release --bins -j 2` + `.\build.ps1`。
4. 提交并推送：`git add -A && git commit -m "..." && git push`。
5. 打 tag 并创建 GitHub Release，附件包含：
   - `diskclean-vX.Y.Z-windows-x64.zip`（顶层目录 `DiskClean-vX.Y.Z/`，含 GUI、CLI、`rules.toml`、`README.md`、`LICENSE`、`使用说明.txt`、启动脚本、截图、完整文档与 SECURITY/AGENTS/CONTRIBUTING/CHANGELOG）
   - `diskclean.exe`、`diskclean-cli.exe`
   - `diskclean-vX.Y.Z-SHA256SUMS.txt`
6. 发布说明写明新功能、破坏性变更、校验方式和部署注意；正文尽量直接给出 zip 的 SHA256。

当前版本：`v0.2.1`。

## Issue / PR 建议包含

- 复现步骤与期望行为
- Windows 版本、DiskClean 版本、Rust 版本
- 规则 ID 或新增规则的路径模式（不要贴个人敏感路径）
- 是否涉及管理员权限 / 应用正在运行 / 自动结束后台进程
- 相关 `scan --json` / `clean --json` 输出片段（脱敏后）
