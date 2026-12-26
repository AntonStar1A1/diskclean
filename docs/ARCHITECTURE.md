# 架构与开发说明

## 总览

```text
┌──────────────┐      ┌──────────────────┐
│ diskclean.exe│      │ diskclean-cli.exe│
│  egui GUI    │      │ CLI + AI JSON    │
└──────┬───────┘      └────────┬─────────┘
       │                       │
       └──────────┬────────────┘
                  ▼
        ┌─────────────────────┐
        │  diskclean (lib)    │
        │ model / rules /     │
        │ fsutil / scan /     │
        │ clean / suggest /   │
        │ winutil             │
        └─────────┬───────────┘
                  │
      ┌───────────┼────────────┐
      ▼           ▼            ▼
  rules.toml   logs/*.json   Windows APIs
```

两个二进制共享 `src/lib.rs` 中的实现：

- **`diskclean.exe`**：`src/main.rs` 中是 eframe/egui 界面；启动时自动请求管理员权限（除非 `--no-elevate`），自动扫描，勾选规则，一键清理。
- **`diskclean-cli.exe`**：`src/cli.rs` 是给脚本/AI 的命令行入口；所有主要命令都支持 `--json`；选中需要管理员的规则时会自动通过 `runas` 启动隐藏的 `__elevated-clean` 子命令并等待结果。

## 模块职责

| 文件 | 职责 |
| --- | --- |
| `src/model.rs` | 所有数据结构（`Rule`、`RuleFile`、`ScanReport`、`CleanReport`、`SuggestReport` 等）、枚举、`format_bytes`；定义 JSON 契约（`SCHEMA_VERSION = 1`） |
| `src/rules.rs` | 默认 10 条规则、`rules_path()`、`load_rules`/`save_rules`、校验、`upsert_rule`；规则文件注释头 |
| `src/fsutil.rs` | 环境变量展开、通配符匹配、路径展开、保护清单 `protect_specs`、`is_protected`/`contains_protected`、体积统计 `inspect_path`、删除 `delete_entry`/`delete_for_mode` |
| `src/scan.rs` | 并行扫描规则（`rayon`）、单规则/单目标状态判断、进程状态、`ScanReport` 组装、人类可读输出 |
| `src/clean.rs` | 清理主流程（进程检查/结束、年龄限制、保护检查、按 mode 删除）、`CleanReport`、JSON 日志写入 |
| `src/suggest.rs` | 候选目录发现（`%LOCALAPPDATA%`/`%APPDATA%`/`%PROGRAMDATA%` 直接子项，或 `--path`）、关键词/体积筛选、规则草稿生成 |
| `src/winutil.rs` | Win32 封装：管理员检测（`IsUserAnAdmin`）、`ShellExecuteW("runas")`、`GetDiskFreeSpaceExW`、`tasklist`/`taskkill`、可见窗口判断、消息框 |
| `src/main.rs` | egui 界面、后台线程通道（扫描/清理不阻塞 UI）、中文字体加载、结果展示 |
| `src/cli.rs` | 参数解析、各子命令、JSON/文本输出、UAC 提权请求-结果文件协议 |

## 主要数据流

### 规则加载

1. `rules_path()`：`DISKCLEAN_RULES` 非空则使用它，否则取当前 exe 所在目录的 `rules.toml`。
2. 文件存在 → 读取（容忍 UTF-8 BOM）→ `toml::from_str::<RuleFile>`（`deny_unknown_fields`）→ `validate_rule_file`。
3. 文件不存在 → 用 `default_rules()` 创建并保存。
4. 解析/校验失败直接返回错误，不会覆盖已有文件。

### 扫描（只读）

`scan_rules()` / `scan_with_suggestions()`：

1. `list_processes()` 一次获取进程及是否有可见窗口。
2. `rayon` 并行对每条规则调用 `scan_rule()`：
   - `expand_rule()` 展开环境变量与通配符；
   - 每个目标 `scan_target()` 检查保护路径、存在性、reparse point、按 mode 统计（`inspect_path` 递归求和）与 `min_age_days`；
   - 根据进程、管理员、错误情况给出规则 `status` / `message`。
3. 汇总 `total_bytes` / `total_files` / `total_reclaimable_bytes`（只统计 `ok` 规则）。
4. 若请求 `--suggest`，对默认根执行候选发现并填入 `candidates`。

### 清理

`clean_rules()` 顺序遍历选中规则：

1. 非管理员且 `requires_admin` → 记录 `skipped_needs_admin`。
2. 检查相关进程：
   - 有可见窗口 → `skipped_needs_close`；
   - 无可见窗口、`auto_close=true`、规则 `auto_close_background=true` → `taskkill /F /PID`，等 1.2 秒后复查；
   - 仍存在 → `skipped_needs_close`。
3. 展开路径，对每个目标检查 `is_protected`，然后 `delete_for_mode`：
   - 删除前再次检查保护；递归删除每个子项时也检查保护；
   - reparse point 顶层跳过；递归遇到 reparse 只删除链接本身；
   - 记录成功删除字节/数量、失败错误（每条规则最多 30 条）。
4. 汇总 `disk_before`/`disk_after`、写入 `logs/clean-YYYYMMDD-HHMMSS-mmm-pid.json`、返回 `CleanReport`。

### CLI 提权

1. `clean` 选中规则含 `requires_admin` 且当前非管理员：写请求 JSON（规则路径、ID 列表、`auto_close`）到 `%TEMP%`。
2. `ShellExecuteW(..., "runas", exe, "__elevated-clean \"req\" \"res\"", ..., SW_HIDE)`。
3. 子命令读取请求、重新加载规则、执行 `clean_rules`，原子写入结果文件（临时文件 + rename）。
4. 父进程轮询结果文件（最长 900 秒）并清理临时文件；UAC 取消会返回错误 JSON。

### GUI

- `App::ui()` 在 `eframe` 的 `App` trait 中驱动；消息通过 `std::sync::mpsc` 通道从工作线程返回；`busy` 时每 100ms 请求重绘。
- 工作线程分别调用 `scan_rules` / `clean_rules`；清理完成后自动再启动扫描。
- 中文字体依次尝试 `C:\Windows\Fonts\msyh.ttc`、`msyhbd.ttc`、`simhei.ttf`、`simsun.ttc`、`Deng.ttf`。
- 默认勾选状态来自 `Rule.enabled`；每次启动重新读取规则文件。

## 不变式（修改代码时保持）

1. 任何删除前必须经过 `is_protected`（目标层和递归子项层）；不要绕过保护清单。
2. 规则扫描/候选发现绝不能修改文件；只有 `clean` 可以删除。
3. JSON 字段/状态枚举是外部契约：不兼容修改必须递增 `SCHEMA_VERSION` 并更新 `docs/AI.md`。
4. 规则对象严格解析（`deny_unknown_fields`）；新增字段需更新 `src/model.rs`、`rules.toml` 默认数据、文档与测试。
5. 路径统计使用逻辑大小 `metadata.len()`；如果要改成 NTFS 分配大小需要单独设计并更新文档。
6. `clean --all` 只包含 `enabled=true`；显式 `--rule` 可指定禁用规则。
7. 进程只有在无可见窗口且规则允许 `auto_close_background` 时才能被结束后清理；切勿关闭可见窗口。
8. 清理/扫描错误必须是可恢复的（记录并继续），不能因单个占用文件崩溃。

## 构建、测试与发布

- 依赖：Rust edition 2024；`eframe 0.38.1`、`windows-sys 0.101.0`、`rayon 1.12`、`serde`/`serde_json`、`toml 1.2.3`、`chrono 0.4`。
- 构建：`cargo build --release --bins`（或 `build.ps1`，会复制两个 exe 到项目根）。
- 测试：`cargo test`（7 个单元测试）；CLI 冒烟：`diskclean-cli.exe scan --json`。
- 发布：`git tag vX.Y.Z`，推送后在 GitHub Releases 上传 zip、两个 exe 和 `SHA256SUMS`；发布说明记录变更和校验值。当前版本 `v0.1.2`。

## 常用扩展点

- **增加默认规则**：在 `src/rules.rs::default_rules()` 增加 `Rule`，同步更新 `rules.toml`（本地根目录）、README 规则表、`docs/RULES.md` 和 CHANGELOG。
- **增加 CLI 参数/子命令**：修改 `src/cli.rs` 的解析和 `HELP`，同步更新 `docs/CLI.md`、`docs/AI.md`（如输出变化）。
- **调整保护清单**：修改 `src/fsutil.rs::protect_specs`，同步更新 `docs/SAFETY.md` 并添加/更新测试。
- **调整候选发现**：修改 `src/suggest.rs`，更新 `docs/AI.md` 的 Candidate 说明和 `docs/CLI.md` 的 `suggest` 行为说明。
- **GUI 界面**：修改 `src/main.rs`；注意保持后台线程模型，避免在 UI 线程做文件遍历。
