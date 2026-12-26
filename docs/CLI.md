# 命令行参考（diskclean-cli）

`diskclean-cli.exe` 是 DiskClean 的命令行和 AI 接口。清理命令必须显式传 `--yes`；`scan` / `suggest` / `rules list` / `rules validate` 默认只读（`scan --plan` 会写计划文件）。JSON 契约 `schema_version = 2`。

## 约定

| 项目 | 说明 |
| --- | --- |
| 程序 | `diskclean-cli.exe`（与 `diskclean.exe` 同目录） |
| JSON 输出 | 加 `--json` 时 stdout 输出纯 JSON；错误对象统一为 `{"ok":false,"error":{"code","message"},...}` |
| 人类可读输出 | 不带 `--json` 时正常内容写 stdout，错误写 stderr |
| 环境变量 | `DISKCLEAN_RULES` 覆盖规则路径；`DISKCLEAN_LOG_DIR` 覆盖日志/计划根目录 |
| 错误码/退出码 | 见下表；`command` 字段在错误里通常是错误码名 |

## 退出码

| 退出码 | 含义 |
| --- | --- |
| `0` | 成功 |
| `1` | 规则校验失败（`rules_invalid`） |
| `2` | 用法错误（缺少参数/互斥参数/缺少 `--yes` 等，`usage`） |
| `3` | 未知规则（`unknown_rule`） |
| `4` | 规则文件不存在（`rules_missing`） |
| `5` | UAC 取消/无法启动管理员进程（`uac_cancelled`） |
| `6` | UAC 超时或提权子进程失败（`uac_timeout` / `elevated_failed`） |
| `7` | 扫描或清理有 partial/error 规则（`ok:false`） |
| `8` | 运行错误（`runtime`） |
| `9` | 计划无效/过期/目标变化（`plan_invalid` / `plan_expired` / `plan_stale`） |

清理/扫描出现 `partial`/`error` 时，报告 JSON 里 `ok:false`、`has_errors:true`，进程退出码为 `7`（即使部分规则成功）。

## 全局命令

```bat
diskclean-cli.exe help
diskclean-cli.exe --help
diskclean-cli.exe -h
diskclean-cli.exe version
diskclean-cli.exe version --json
```

`version --json` 返回 `{ok, command:"version", tool_version, schema_version}`。

## scan —— 扫描规则目标（默认只读）

```bat
diskclean-cli.exe scan [--suggest] [--min-mb N] [--plan] [--rule ID[,ID...]]... [--json]
```

| 参数 | 说明 |
| --- | --- |
| `--suggest` | 同时执行候选发现，增加 `candidates` / `candidates_min_bytes` |
| `--min-mb N` | 候选最小体积（MB，默认 `50`，可为 `0`）；仅与 `--suggest` 一起使用 |
| `--plan` | 生成 `plan_id` 并写入 `logs/plans/<id>.json`（默认 10 分钟有效）；无 `--rule` 时计划包含所有 `enabled=true` 规则 |
| `--rule ID` | 只扫描指定规则；支持逗号分隔和重复参数；未知 ID 报错退出码 3 |
| `--json` | 输出 schema v2 的 `ScanReport` |

扫描默认并行执行各规则；读取磁盘可用空间、每条规则的目标/大小/文件数、占用进程、`overlaps_with`、错误数。不会修改用户文件；`--plan` 只写计划文件。

## suggest —— 候选目录发现（只读）

```bat
diskclean-cli.exe suggest [--min-mb N] [--path DIR]... [--json]
```

- 默认查看 `%LOCALAPPDATA%`、`%APPDATA%`、`%PROGRAMDATA%` 的直接子项；`--path` 可重复替换根目录。
- 候选：名称命中关键词或体积前 15，达到 `--min-mb`；最多 120 条，按体积降序。
- `protected=true` 的候选不生成 `suggested_rule`；草稿默认 `enabled=false`、`risk="medium"`，需人工/AI 复核。
- 目录递归统计体积，耗时取决于数据量。

## clean —— 执行清理（永久删除）

```bat
diskclean-cli.exe clean --all --yes [--json] [--auto-close] [--no-elevate] [--no-log]
diskclean-cli.exe clean --rule ID[,ID...] --yes [--json] [--auto-close] [--no-elevate] [--no-log]
diskclean-cli.exe clean --plan PLAN_ID --yes [--json] [--auto-close] [--no-elevate] [--no-log]
```

| 参数 | 说明 |
| --- | --- |
| `--all` | 清理所有 `enabled=true` 的规则（默认仅 npm/temp/Edge/Firefox） |
| `--rule ID[,ID...]` | 指定规则 ID（逗号分隔或重复 `--rule`）；显式指定时可包含 `enabled=false` 的规则 |
| `--plan PLAN_ID` | 按 `scan --plan` 生成的计划执行；校验过期时间、规则文件哈希、规则 ID 和目标摘要；与 `--all`/`--rule` 互斥 |
| `--yes` | **必需**，确认执行清理 |
| `--auto-close` | 允许结束无可见窗口且规则允许的后台进程；**默认关闭** |
| `--no-auto-close` | 兼容旧参数，等价于默认（不自动结束） |
| `--no-elevate` | 不请求 UAC；管理员规则会被跳过（`skipped_needs_admin`） |
| `--no-log` | 本次不写清理日志（`log_path` 为 `null`） |
| `--json` | 输出 schema v2 的 `CleanReport` |

流程：

1. 读取规则；`--plan` 时加载并校验计划（过期/规则变化/目标变化返回退出码 9）。
2. 选择规则（`--all` 只取 `enabled=true`；`--rule` 显式 ID；`--plan` 使用计划里的 ID）。
3. 当前非管理员且选中规则 `requires_admin=true` 且未 `--no-elevate`：写临时请求（含 nonce），通过 `ShellExecuteW("runas")` 启动隐藏的 `__elevated-clean <req> <res> <nonce>`，等待结果（最长 900 秒），校验 nonce 和 `ok`，返回对应退出码。
4. 逐规则重新获取进程快照；有可见窗口/不允许自动结束/关键系统进程 → 跳过该规则。
5. 展开路径 → 逐目标校验保护 → 按 `mode` 删除；`Files` 目标必须是文件；reparse point 顶层跳过，递归只删链接本身；错误最多保留 30 条（`errors_truncated` 记录其余数量）。
6. 清理后 rescan 已选规则，报告 `remaining_bytes`/`remaining_files`；写入日志（默认保留最近 20 份），返回 `log_path`。

示例：

```bat
diskclean-cli.exe clean --all --yes --json
diskclean-cli.exe clean --rule npm-cache,edge-cache --yes --json
diskclean-cli.exe clean --rule temp --yes --no-elevate --json
diskclean-cli.exe clean --rule wps-addons --yes --auto-close --json
diskclean-cli.exe clean --plan plan-20261226120000123-12345 --yes --json
```

> 清理不可恢复（不进入回收站）。GUI 一键清理会先弹确认窗口；CLI 通过 `--yes` 确认。调用方应在用户明确同意后执行。

## rules —— 规则管理

```bat
diskclean-cli.exe rules list [--json]
diskclean-cli.exe rules path
diskclean-cli.exe rules validate [--init] [--json]
diskclean-cli.exe rules add --file RULE.json|- | --rule-json 'RULE_JSON' [--replace] [--json]
diskclean-cli.exe rules remove ID [--json]
diskclean-cli.exe rules reset --force [--json]
diskclean-cli.exe rules export [--file OUT.toml] [--json]
diskclean-cli.exe rules import --file IN.toml|IN.json [--replace] [--json]
```

| 子命令 | 说明 |
| --- | --- |
| `list` | 列出规则；默认只读，规则文件不存在时报错（退出码 4） |
| `path` | 打印当前规则文件路径 |
| `validate` | 解析并校验规则；默认只读，不存在时报错；`--init` 才创建默认规则 |
| `add` | 从 `--file FILE`、`--file -`（stdin）或 `--rule-json` 读 JSON；支持单条/数组/RuleFile；`--replace` 覆盖同 ID；校验失败退出码 1；写前自动备份并返回 `backup_path` |
| `remove` | 按 ID（忽略大小写）删除；不存在退出码 3；写前自动备份 |
| `reset` | 必须 `--force`，恢复内置默认规则；写前自动备份 |
| `export` | 导出当前规则为 TOML（stdout 或 `--file`）；`--json` 返回含 rules 的对象 |
| `import` | 从 TOML/JSON 导入（支持 `--replace`）；写前自动备份 |

文件不存在时只有 `rules validate --init`、`scan`（会创建默认规则）等初始化路径会写文件；`list`/`validate` 默认不产生写副作用。规则字段见 [RULES.md](RULES.md)。

## 计划令牌（plan）与日志

- `scan --plan` 在 `logs/plans/` 写入 `<plan-id>.json`；计划默认 10 分钟有效，绑定规则文件哈希和展开目标摘要。
- `clean --plan` 在执行前重新加载规则并核对：过期 → `plan_expired`；规则文件变化或目标清单变化 → `plan_stale`（退出码 9）。
- 计划不能替代执行时保护检查；每次 clean 仍会逐项校验保护、类型、链接和进程。
- 清理日志：`logs/clean-YYYYMMDD-HHMMSS-mmm-pid.json`，默认保留最新 20 份；`--no-log` 可禁用本次日志。
- 规则修改备份：`rules.toml.bak-YYYYMMDD-HHMMSS-mmm`；需要迁移时用 `rules export` / `rules import`。
- 日志和备份只在本地保存，路径文本可能包含用户名，分享前请脱敏。

## 环境变量

| 变量 | 作用 | 默认 |
| --- | --- | --- |
| `DISKCLEAN_RULES` | 指定规则文件路径 | 程序同目录 `rules.toml` |
| `DISKCLEAN_LOG_DIR` | 指定日志与计划目录根 | 程序同目录 `logs\` |

## 常见错误与处理

| 错误码 | 处理建议 |
| --- | --- |
| `unknown_rule` | 用 `rules list --json` 查看可用 ID / 检查拼写 |
| `rules_invalid` | `rules validate --json` 查看路径/字段/保护错误；修正后重试 |
| `plan_stale` / `plan_expired` | 重新 `scan --plan --json`，不要用旧计划重试 |
| `uac_cancelled` | 用户在 UAC 点“否”；可改用 `--no-elevate` 跳过管理员规则 |
| `uac_timeout` | 等待 UAC 用户操作超时；先查 `logs/clean-*.json` 是否已产生，不要盲目重试 |
| `elevated_failed` | 管理员子进程失败或 nonce 不匹配；查看返回错误，确认没有旧进程仍在运行 |
| `runtime` | 文件读写/IO 错误；检查程序目录可写、规则文件权限 |
