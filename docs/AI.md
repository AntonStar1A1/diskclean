# AI / Agent 接口说明（schema_version = 2）

`diskclean-cli.exe` 是 DiskClean 给 AI/Agent 的机器接口：磁盘遍历、统计、候选发现、规则读写、计划校验都由软件完成，AI 只读 JSON 并做判断。这样可以避免 Agent 自己递归扫盘消耗 token，也避免重复实现删除逻辑。

> **原则**：`scan` / `suggest` / `rules list` / `rules validate` 默认只读；`scan --plan` 只额外写计划文件。`clean` 会永久删除文件，**必须先得到用户明确同意**，`--yes` 只是防误调用保护，不等于授权。

## 30 秒上手

```powershell
# 1. 只读扫描 + 候选发现，生成计划（默认 10 分钟有效）
.\diskclean-cli.exe scan --suggest --min-mb 50 --plan --json

# 2. 复核规则并写入（自动备份旧规则）
.\diskclean-cli.exe rules add --file .\new-rule.json --replace --json
.\diskclean-cli.exe rules validate --json

# 3. 验证并生成新计划
.\diskclean-cli.exe scan --plan --json

# 4. 经用户明确同意后，按计划清理（校验规则/目标未变化）
.\diskclean-cli.exe clean --plan PLAN_ID --yes --json
```

没有计划时也可 `clean --all --yes --json` 或 `clean --rule id1,id2 --yes --json`；`--all` 只包含 `enabled=true`（默认仅 4 条低风险规则）。

## 推荐 Agent 工作流

1. **扫描现状**：`scan --json`，读取 `rules[].bytes`、`status`、`message`、`running_processes`、`overlaps_with`、`targets`。不要自己遍历文件系统。
2. **发现新规则**（需要时）：`scan --suggest --min-mb 50 --plan --json` 或 `suggest --path <dir> --json`。读取 `candidates`。
3. **审查候选**：
   - `protected=true` → 忽略，不要创建规则。
   - `covered_by` 非空 → 候选已被现有规则目标覆盖，通常不需要重复。
   - `suggested_rule` 只是草稿（`enabled=false`），必须复核 `mode`、`requires_admin`、`processes`、`min_age_days`、`paths` 和 `risk/rebuild_note`。
   - 目录名含 `cache/log/temp/tmp` 时草稿用 `contents`，其他目录用 `dir`，文件用 `files`；草稿猜测不一定准确。
   - 需要关闭的应用补 `processes`（不带 `.exe`，小写）；不能引用关键系统进程。
   - 不确定的数据保持 `enabled: false`。
4. **写入规则**：写临时 JSON 文件，`rules add --file <file> --replace --json`；支持单条规则对象、数组或 `{"version":1,"rules":[...]}`。返回 `backup_path`。
5. **验证**：`rules validate --json` + `scan --rule <id> --json`，确认 `bytes` 合理、`status` 不是 `protected`/`error`（除非预期）。路径安全校验在加载/新增时执行。
6. **清理**：只有用户明确要求后执行 `clean --plan PLAN_ID --yes --json`（推荐）或 `clean --all/--rule ... --yes --json`。查看每条规则的 `status`、`freed_bytes`、`errors`、`log_path`、`disk_free_delta_bytes`、`remaining_bytes`。
7. **复查**：清理报告已包含 rescan 的 `remaining_bytes` / `remaining_files`；可再执行 `scan --json` 确认。

## 信封与错误

所有主要报告（scan/clean/suggest）包含：

| 字段 | 说明 |
| --- | --- |
| `schema_version` | `2` |
| `ok` | 本次命令是否成功（`clean`/`scan` 有 `error`/`partial` 规则时为 `false`） |
| `command` | `scan` / `clean` / `suggest` |
| `tool_version` | 程序版本（如 `0.2.3`） |
| `request_id` | 本次请求 ID（时间+pid）；提权结果用 nonce 校验 |
| `started_at` | RFC3339 带本地时区偏移 |
| `duration_ms` | 执行耗时（毫秒） |
| `has_errors` | 是否有 `error`/`partial` |

错误对象统一为：

```json
{
  "ok": false,
  "command": "unknown_rule",
  "tool_version": "0.2.3",
  "request_id": "...",
  "error": { "code": "unknown_rule", "message": "未知规则: foo" }
}
```

退出码：

| 退出码 | 含义 / code |
| --- | --- |
| 0 | 成功 |
| 1 | 规则校验失败（`rules_invalid` / `rules_validate`） |
| 2 | 用法错误（`usage`） |
| 3 | 未知规则（`unknown_rule`） |
| 4 | 规则文件不存在（`rules_missing`） |
| 5 | UAC 取消（`uac_cancelled`） |
| 6 | UAC 超时或提权失败（`uac_timeout` / `elevated_failed`） |
| 7 | 扫描/清理有 partial/error（`ok:false`） |
| 8 | 运行错误（`runtime`） |
| 9 | 计划无效/过期/目标变化（`plan_invalid` / `plan_expired` / `plan_stale`） |

## 数据结构

### ScanReport

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `schema_version` | number | 2 |
| `ok` | bool | 无 `error`/`partial` 规则时为 true |
| `command` | string | `scan` |
| `tool_version` / `request_id` / `started_at` / `duration_ms` | | 信封字段 |
| `has_errors` | bool | 是否有错误 |
| `admin` | bool | 当前是否管理员 |
| `rules_path` | string | 规则文件路径 |
| `scanned_at` | string | RFC3339 时间 |
| `disk` | DiskInfo | 系统盘信息 |
| `rules` | RuleScan[] | 每条规则结果 |
| `total_bytes` | number | 所有规则目标体积（含 needs_admin/needs_close） |
| `total_files` | number | 所有规则文件数 |
| `total_reclaimable_bytes` | number | 仅 `status=="ok"` 的规则体积 |
| `candidates` | Candidate[]（可选） | 仅 `--suggest` |
| `candidates_min_bytes` | number（可选） | 仅 `--suggest` |
| `plan` | PlanInfo（可选） | 仅 `--plan` |

`DiskInfo`：`{drive,total_bytes,free_bytes}`（`free_bytes` 是调用者可用空间）。

### RuleScan

`id`、`name`、`category`、`mode`、`requires_admin`、`enabled`、`bytes`、`files`、`targets`、`status`、`message`、`running_processes`、`skipped_recent_bytes`、`error_count`、`overlaps_with`。

`status`：`ok` / `partial` / `error` / `needs_admin` / `needs_close`。
- `ok`：可清理（体积 0 时也可能 ok，`message` 为“无可清理项”）。
- `needs_admin`：非管理员且规则要求管理员（仍统计大小）。
- `needs_close`：相关进程有可见窗口，或规则不允许自动结束且进程存在；关键系统进程也归此类并跳过。
- `partial` / `error`：部分或全部目标读不到/受保护/展开失败。

`overlaps_with`：与本规则目标存在相同或祖先/后代关系的其他规则 ID。

### TargetScan

`path`、`exists`、`bytes`、`files`、`status`、`message`、`skipped_recent_bytes`、`error_count`。

`status`：`ok` / `missing` / `no_match` / `skipped_recent` / `protected` / `skipped_link` / `partial` / `error`。

### Candidate / SuggestReport

`SuggestReport`：信封字段 + `rules_path`、`generated_at`、`min_bytes`、`roots`、`candidates`。

`Candidate`：

| 字段 | 说明 |
| --- | --- |
| `path` / `bytes` / `files` / `root` / `reason` | 候选信息 |
| `covered_by` | 现有规则 ID 列表（候选路径位于该规则目标内） |
| `protected` | 位于保护区域，或候选内部包含保护根；不会生成草稿 |
| `suggested_rule` | `Rule` 草稿或 `null`；草稿默认 `enabled=false`、`risk="medium"` |

候选筛选：名称命中关键词（`cache`/`cache2`/`updater`/`update`/`log`/`temp`/`tmp`/`crash`/`dump`/`addon`/`playwright`/`registry`/`electron`/`cef`/`trash`）或体积前 15；达到 `--min-mb`；默认只看 `%LOCALAPPDATA%`、`%APPDATA%`、`%PROGRAMDATA%` 直接子项；最多 120 条。

### PlanInfo（`scan --plan` / `clean --plan`）

| 字段 | 说明 |
| --- | --- |
| `id` | 计划 ID，例如 `plan-20261226120000123-12345` |
| `created_at` / `expires_at` | RFC3339；默认 10 分钟有效 |
| `rules_path` | 生成计划时的规则文件路径 |
| `rules_hash` | 规则文件内容哈希（FNV-1a，用于发现变化，不是安全签名） |
| `target_digest` / `target_count` | 展开后的规则目标清单摘要与数量 |
| `rule_ids` | 计划包含的规则 ID |

计划保存在 `logs/plans/<id>.json`（`DISKCLEAN_LOG_DIR` 可覆盖根目录）。`clean --plan` 会重新加载规则、校验过期时间、规则文件哈希、规则 ID 与目标摘要；任一变化返回 `plan_stale`/`plan_expired`（退出码 9），不会执行旧计划。**计划不能替代执行时的保护检查**：clean 仍会逐项检查保护、类型、链接和进程。

### CleanReport

信封字段 + `admin`、`rules_path`、`cleaned_at`、`disk_before`、`disk_after`、`freed_bytes`、`disk_free_delta_bytes`、`remaining_bytes`、`remaining_files`、`deleted_files`、`skipped_files`、`rules`、`log_path`。

- `freed_bytes`：成功删除文件的逻辑长度之和。
- `disk_free_delta_bytes`：`disk_after.free_bytes - disk_before.free_bytes`（可能受其他进程影响，也可能与逻辑大小不同）。
- `remaining_bytes` / `remaining_files`：清理后对已选规则的 rescan 结果。
- `log_path`：日志路径；`--no-log` 或写入失败时为 `null`。

### RuleClean

`id`、`name`、`status`、`freed_bytes`、`deleted_files`、`skipped_files`、`skipped_recent_bytes`、`protected_skipped`、`errors_truncated`、`message`、`errors`。

`status`：`ok` / `partial` / `error` / `skipped_needs_admin` / `skipped_needs_close`。错误列表最多保留 30 条，其余数量在 `errors_truncated`。

### 其他 JSON

| 命令 | 结构 |
| --- | --- |
| `version --json` | `{ok, command:"version", tool_version, schema_version}` |
| `rules list --json` | `{ok, command:"rules_list", tool_version, rules_path, count, rules}` |
| `rules validate --json` | `{ok, command:"rules_validate", tool_version, rules_path, count, errors}`；失败时带 `error:{code,message}` |
| `rules add --json` | `{ok, command:"rules_add", tool_version, rules_path, added, replaced, count, backup_path}` |
| `rules remove --json` | `{ok, command:"rules_remove", tool_version, rules_path, removed, count, backup_path}` |
| `rules reset --json` | `{ok, command:"rules_reset", tool_version, rules_path, count, backup_path}` |
| `rules export --json` | `{ok, command:"rules_export", tool_version, rules_path, file, rules}` |
| `rules import --json` | `{ok, command:"rules_import", tool_version, rules_path, added, replaced, count, backup_path}` |

## 示例：新增规则

```json
{
  "id": "my-app-cache",
  "name": "MyApp 缓存",
  "description": "示例：MyApp 的缓存目录",
  "category": "cache",
  "mode": "contents",
  "paths": ["%LOCALAPPDATA%\\MyApp\\Cache"],
  "requires_admin": false,
  "processes": ["myapp"],
  "auto_close_background": false,
  "min_age_days": 0,
  "enabled": false,
  "risk": "medium",
  "rebuild_note": "按需重新生成",
  "tested_app_version": "",
  "last_verified": ""
}
```

```powershell
.\diskclean-cli.exe rules add --file .\my-app-cache.json --replace --json
.\diskclean-cli.exe rules validate --json
.\diskclean-cli.exe scan --rule my-app-cache --json
```

## 安全与权限提示

- `protected=true` 的候选/目标不要绕过；保护清单见 [SAFETY.md](SAFETY.md)。
- `clean --all` 只包含 `enabled=true` 的规则；`clean --rule ID` 可显式指定禁用规则。
- 默认不自动结束进程；需要时显式 `--auto-close`。关键系统进程绝不会被结束。
- 需要管理员权限的规则在非管理员进程会跳过；CLI 在选中时自动 UAC（`--no-elevate` 可禁用）。
- 清理永久删除，不进回收站；未经用户明确同意不要执行 `clean`。
- 数据都在本机处理，不联网、不上传。
