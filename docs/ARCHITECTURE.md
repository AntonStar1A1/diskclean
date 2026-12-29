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
      ┌───────────┼────────────┬──────────────┐
      ▼           ▼            ▼              ▼
  rules.toml   logs/*.json   logs/plans/    Windows APIs
               (+ .bak 备份)   (<plan>.json)
```

两个二进制共享 `src/lib.rs` 中的实现：

- **`diskclean.exe`**（`src/main.rs`）：eframe/egui 任务页；统一视觉 token（浅灰背景、白色内容面板、蓝绿色主操作色、状态色/字号/间距）；内容最大宽度 1320 px 居中，宽窗口“规则列表 + 右侧清理摘要”，窄窗口上下堆叠；启动不自动请求管理员权限（延后到确认清理管理员规则时，通过 `--elevated-clean` 子进程 + nonce 提权）；单实例互斥；规则按用途分组，行布局自适应，名称/说明自然换行、大小右对齐、状态独立显示；零字节规则显示灰色“当前无可清理内容”；低风险项默认显示，其余收进“更多项目”；主按钮显示“清理已选项目 · 预计释放 X”；确认窗口分类列出可执行项/跳过项/可能结束的进程；清理完成后顶部绿色结果摘要显示逻辑释放量、删除/跳过数量、各规则结果、剩余可回收量、系统实测磁盘可用空间变化和日志入口；扫描超过 5 分钟过期且不能直接清理。
- **`diskclean-cli.exe`**（`src/cli.rs`）：脚本/AI 入口；schema v2 JSON 信封、统一错误对象/退出码、计划令牌、UAC 提权 nonce、规则备份/导入导出。

## 模块职责

| 文件 | 职责 |
| --- | --- |
| `src/model.rs` | 数据结构（`Rule`、`RuleFile`、`ScanReport`、`CleanReport`、`SuggestReport`、`PlanInfo`、`ErrorInfo`）、`SCHEMA_VERSION = 2`、RFC3339 时间、请求 ID、FNV 哈希、`format_bytes` |
| `src/rules.rs` | 默认 24 条规则（默认只启用 4 条低风险规则 + 风险/重建/验证元数据）、`rules_path`/`load_rules`/`load_rules_existing`/`save_rules`（自动备份）、校验（路径安全 + 保护 + 关键进程）、`upsert_rule`、注释头 |
| `src/fsutil.rs` | env/`%VAR%`、单级通配符、路径规范化校验（拒绝 UNC/设备/相对/`.`/`..`/尾点）、保护清单与 `GetFullPathNameW`/`GetLongPathNameW` 规范化、体积统计、删除、reparse 处理、错误截断/受保护计数 |
| `src/scan.rs` | 并行扫描（rayon）、单规则/单目标状态、进程状态（关键进程）、`overlaps_with`、`ScanReport`（信封、`ok`/`has_errors`） |
| `src/clean.rs` | 清理流程（每规则重新快照进程、显式自动关闭、保护/类型检查、按 mode 删除）、清理后 rescan、`CleanReport`、日志（保留 20 份）、计划创建/加载/校验 |
| `src/suggest.rs` | 候选目录发现（根直接子项、关键词/体积筛选）、规则草稿（默认禁用） |
| `src/winutil.rs` | Win32 封装：管理员检测、`ShellExecuteW("runas")`、进程/可见窗口、磁盘空间、单实例 mutex、关键系统进程黑名单、消息框 |
| `src/main.rs` | egui UI、后台线程通道、中文字体、确认/关于窗口、规则重载/默认重建、日志/规则文件夹入口 |
| `src/cli.rs` | 参数解析、JSON/文本输出、错误码/退出码、提权协议（nonce + 结果校验）、plan、rules export/import、规则管理 |

## 主要数据流

### 规则加载

1. `rules_path()`：`DISKCLEAN_RULES` 非空则使用它，否则当前 exe 目录的 `rules.toml`。
2. 文件存在 → 读取（容忍 UTF-8 BOM）→ `toml::from_str::<RuleFile>`（`deny_unknown_fields`）→ `validate_rule_file`（含路径规范化/保护/关键进程检查）。
3. 文件不存在 → `default_rules()` 创建并保存；解析/校验失败直接返回错误，不覆盖已有文件。
4. `load_rules_existing` 供只读命令使用，不会创建文件；`rules validate --init` 才显式初始化。

### 扫描（默认只读）

1. `list_processes()` 一次获取进程及可见窗口状态。
2. `rayon` 并行 `scan_rule()`：`expand_rule`（环境变量+通配符，去重）→ 每目标 `scan_target`（保护、存在性、reparse、mode/年龄统计）→ 规则状态（管理员/进程/关键进程/错误）。
3. 计算规则目标重叠 `overlaps_with`，汇总总量；`has_errors` 由 `error`/`partial` 规则决定，`ok = !has_errors`。
4. `--suggest` 追加候选；CLI `--plan` 额外生成计划（规则哈希+目标摘要）写入 `logs/plans/`。

### 清理

1. 选择规则：`--all` 只取 `enabled=true`；`--rule` 显式 ID；`--plan` 先校验计划（过期/规则哈希/目标摘要）再取 ID。
2. 逐规则重新 `list_processes()`；有窗口/不允许自动结束/关键系统进程 → 跳过；只有显式 `auto_close`（GUI 复选框/CLI `--auto-close`/规则允许）且无窗口时才 `taskkill /F /PID` 后等待复查。
3. 展开路径 → `is_protected` → `delete_for_mode`（保护/类型/年龄）；`Files` 入口强制 `is_file`；错误最多 30 条并记录 `errors_truncated`/`protected_skipped`。
4. 汇总 `disk_before`/`disk_after`、`freed_bytes`、`disk_free_delta_bytes`、清理后 rescan 的 `remaining_bytes`；写日志（默认保留 20 份、`--no-log` 可关）。

### CLI 提权握手

1. 非管理员且选中规则含 `requires_admin`、未 `--no-elevate`：写请求 JSON（规则路径、ID、auto_close、write_log、nonce）到 `%TEMP%`。
2. `ShellExecuteW(..., "runas", exe, "__elevated-clean \"req\" \"res\" nonce", ..., SW_HIDE)`。
3. 子命令读取请求、加载规则、执行清理、把 `request_id` 设为 nonce，原子写入结果（临时文件+rename）。
4. 父进程轮询（最长 900 秒），校验 nonce 与 `ok`，按结果返回退出码（5/6/7/0）；临时文件清理。

### 计划令牌

- `scan --plan` → `create_plan`：选择规则（无 `--rule` 时为 enabled 规则）、计算 `rules_file_hash` 与 `target_digest`/`target_count`，写 `logs/plans/<id>.json`，10 分钟过期。
- `clean --plan` → `load_plan` + `verify_plan`：重新加载规则、校验路径/过期/哈希/目标摘要；任一变化返回 `plan_stale`/`plan_expired`（退出码 9）。执行时仍逐项检查保护/类型/链接。

### GUI

- `App::ui()` 在 eframe `App` trait 中驱动；`std::sync::mpsc` 通道回传扫描/清理结果，`busy` 时 100ms 重绘。
- 默认勾选来自 `Rule.enabled`（4 条低风险）；主界面按用途分组、每项一行，详情/目标路径在“详情”窗口查看；低风险项直接显示，其余在“更多项目”折叠区内。
- 主按钮显示“清理已选项目 · 预计释放 X”；扫描超过 5 分钟视为过期，过期时禁用清理并提示“重新扫描”；确认窗口分类列出可执行项、跳过/受限项、将结束的后台进程。
- 清理完成后顶部绿色结果条保留释放量、每条规则结果、清理后剩余量和日志路径，同时自动重新扫描；外层 ScrollArea 保证最小窗口可滚动。
- 启动时不提权；只有确认清理包含 `requires_admin` 的规则时，工作线程通过 UAC 启动 `--elevated-clean` 子进程并等待结果（nonce 校验）；UAC 取消只在状态栏提示。
- 规则错误状态支持重新加载/默认重建（自动备份）/打开文件夹；关于窗口显示版本、路径、CLI 用法、日志/规则文件夹入口与更新指引；单实例 mutex；标题栏含版本号。

## 不变式（修改代码时保持）

1. 任何删除前必须经过 `is_protected`（目标层和递归子项层）；不得绕过保护清单或由规则校验写入受保护路径。
2. 规则扫描/候选发现默认不改文件；只有 `clean` 删除；`scan --plan` 只写计划文件。
3. JSON 字段/状态/错误码/退出码是外部契约：不兼容修改必须递增 `SCHEMA_VERSION` 并更新 `docs/AI.md`/`docs/CLI.md`。
4. 规则对象严格解析（`deny_unknown_fields`）；新增字段需同时更新 `src/model.rs`、默认规则、文档与测试。
5. 路径只接受盘符绝对路径，拒绝 UNC/设备/相对/`.`/`..`/尾点空格；保护匹配在规范化（GetFullPathNameW+GetLongPathNameW）后进行。
6. `Files` 目标必须是文件；顶层 reparse 跳过，递归只删链接本身，不跟随目标。
7. 大小按 `metadata.len()` 逻辑大小；`ok` 在 partial/error 时为 false；`clean` 有部分/错误时 CLI 退出码 7。
8. 进程只有无可见窗口、显式允许且非关键系统进程时才能结束；默认不自动结束。
9. 计划令牌不能替代执行时保护检查；规则/目标变化时计划失效。
10. 规则修改前自动备份；日志默认保留 20 份；不要把日志/备份/`target/` 提交到 git。

## 构建、测试与发布

- 依赖：Rust edition 2024；`eframe 0.38.1`、`windows-sys 0.101.0`、`rayon 1.12`、`serde`/`serde_json`、`toml 1.2.3`、`chrono 0.4`。
- 构建：`cargo build --release --bins -j 2`（或 `build.ps1` 复制两个 exe 到项目根）。本机并发过高时 cargo 偶发编译错误，建议 `-j 2`。
- 测试：`cargo test --lib`（9 个单元测试）；CLI 冒烟：`scan --json`、`version --json`、`rules validate --json`。
- 发布：`git tag vX.Y.Z`，推送后在 GitHub Releases 上传顶层目录 zip、两个 exe 和 `SHA256SUMS`；发布说明写明变更/校验值。当前版本 `v0.2.3`。

## 常用扩展点

- **增加默认规则**：`src/rules.rs::default_rules()`（含风险/重建/验证元数据），同步 `rules.toml`、`README.md`、`docs/RULES.md`、CHANGELOG。
- **增加 CLI 参数/子命令**：`src/cli.rs` 解析 + `HELP`，同步 `docs/CLI.md`、`docs/AI.md`（输出/错误码变化）与 README。
- **调整保护清单**：`src/fsutil.rs::protect_specs`，同步 `docs/SAFETY.md`、`SECURITY.md` 并更新测试。
- **调整候选发现**：`src/suggest.rs`，更新 `docs/AI.md` Candidate 说明与 `docs/CLI.md`。
- **GUI**：`src/main.rs`；保持后台线程模型，避免 UI 线程遍历文件；更新 README 图形界面/常见现象。
- **后续规则扩展**（浏览器多 Profile、pnpm/pip/uv/NuGet、国产软件窄缓存等）：先在真实 Windows 用 `scan --suggest` 验证，默认 `enabled=false`，补充保护例外、风险和重建说明，再考虑提升为默认。
