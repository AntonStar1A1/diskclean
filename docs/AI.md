# AI / Agent 接口说明

`diskclean-cli.exe` 是 DiskClean 提供给 AI agent 的机器接口：磁盘遍历、大小统计、候选发现、规则读写都由软件完成，AI 只读取 JSON 并做判断。这样可以避免 agent 自己递归扫描文件系统而消耗大量 token，也避免重复实现删除逻辑。

> **原则**：`scan` / `suggest` / `rules list` / `rules validate` 是只读的，可随时调用；`clean` 会永久删除文件，**必须先得到用户明确同意**，`--yes` 只是防误调用的技术保护，不等于用户授权。

## 30 秒上手

```powershell
# 1. 扫描当前规则（只读），看 JSON
.\diskclean-cli.exe scan --json

# 2. 扫描并给候选目录/规则草稿（只读）
.\diskclean-cli.exe scan --suggest --min-mb 50 --json

# 3. 把复核后的规则写入 rules.toml（只读文件修改，不删数据）
.\diskclean-cli.exe rules add --file .\new-rule.json --replace --json

# 4. 验证规则
.\diskclean-cli.exe rules validate --json
.\diskclean-cli.exe scan --rule my-rule-id --json

# 5. 仅在用户明确同意后清理
.\diskclean-cli.exe clean --all --yes --json
```

## 推荐工作流（给 agent）

1. **扫描现状**：`scan --json`，读取 `rules[].bytes`、`status`、`message`、`running_processes`、`targets`。不要自己遍历文件系统，使用软件返回的大小。
2. **发现新规则**（需要时）：`scan --suggest --min-mb 50 --json` 或 `suggest --path <dir> --json`。读取 `candidates`。
3. **审查候选**：
   - `protected=true` → 忽略，不要创建规则；也不要把受保护目录整体作为规则。
   - `covered_by` 非空 → 候选已在现有规则目标内，通常不需要重复规则。
   - `suggested_rule` 只是草稿，必须复核 `mode`、`requires_admin`、`processes`、`min_age_days`、`paths` 和 `enabled`。
   - 目录名称包含 `cache/log/temp/tmp` 时草稿用 `contents`，其他目录用 `dir`，文件用 `files`；草稿的猜测不一定符合真实数据结构，必要时改成更精确的子路径或 `contents`。
   - 若应用需要关闭才能清理，补充 `processes`（不带 `.exe`，小写）；正在使用的主程序不要设为自动结束。
   - 不确定的数据先设 `enabled: false` 或在说明中保留待确认。
4. **写入规则**：把最终规则写到临时 JSON 文件，执行 `rules add --file <file> --replace --json`；支持单条规则对象、数组或 `{"version":1,"rules":[...]}`。规则 ID 大小写不敏感唯一。
5. **验证**：`rules validate --json` + `scan --rule <id> --json`，确认 `bytes` 合理、`status` 不是 `protected`/`error`/`needs_admin`（除非预期）。
6. **清理**：只有用户明确要求清理后，才执行 `clean --all --yes --json` 或 `clean --rule id1,id2 --yes --json`。查看返回的每条规则 `status`、`freed_bytes`、`errors`、`log_path`；需要管理员时 CLI 自动弹 UAC，等待用户操作（最长 900 秒）。
7. **复查**：清理结束后可再次 `scan --json`，确认剩余空间/规则状态。

## 输入与输出约定

- 所有 CLI 命令都可加 `--json`；stdout 输出纯 JSON（未加 `--json` 时为人类可读文本，错误在 stderr）。
- JSON 错误对象：`{"ok": false, "error": "说明"}`，退出码通常为 `2`。
- 字段名使用 snake_case；大小单位均为字节（`u64`），时间字符串为本地时间 `YYYY-MM-DD HH:MM:SS`。
- 当前 `schema_version = 1`；字段变化（不兼容变更）需递增此值。
- `rules path` 总是打印路径字符串，不返回 JSON。
- `clean` 即使某些规则 `partial`/`error`，命令本身也返回退出码 `0`；请检查 `ok` 与每条规则状态。

## 数据结构

### ScanReport

`scan --json` 和 `scan --suggest --json` 的返回值：

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `schema_version` | number | 当前 `1` |
| `ok` | bool | 扫描是否成功执行 |
| `admin` | bool | 当前进程是否管理员 |
| `rules_path` | string | 本次使用的规则文件路径 |
| `scanned_at` | string | 本地时间 |
| `disk` | DiskInfo | 系统盘信息 |
| `rules` | RuleScan[] | 每条规则的结果 |
| `total_bytes` | number | 所有规则目标体积之和（包含 `needs_admin`/`needs_close` 的规则） |
| `total_files` | number | 所有规则文件数之和 |
| `total_reclaimable_bytes` | number | 仅汇总 `status == "ok"` 的规则体积 |
| `candidates` | Candidate[]（可选） | 仅 `--suggest` 时出现 |
| `candidates_min_bytes` | number（可选） | 仅 `--suggest` 时出现，候选最小字节数 |

`DiskInfo`：`{ "drive": "C:", "total_bytes": 0, "free_bytes": 0 }`（`free_bytes` 来自 `GetDiskFreeSpaceExW` 的调用者可用空间）。

### RuleScan

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `id` | string | 规则 ID |
| `name` | string | 规则名 |
| `category` | string | 分类 |
| `mode` | `dir` / `contents` / `files` | 删除模式 |
| `requires_admin` | bool | 规则是否要求管理员 |
| `enabled` | bool | 规则是否默认启用 |
| `bytes` | number | 目标体积（逻辑文件长度，非磁盘分配大小） |
| `files` | number | 文件数 |
| `targets` | TargetScan[] | 每个展开后的目标详情 |
| `status` | string | `ok` / `partial` / `error` / `needs_admin` / `needs_close` |
| `message` | string | 人可读说明（可能为空） |
| `running_processes` | string[] | 命中的进程名（小写、无 `.exe`） |
| `skipped_recent_bytes` | number | 因 `min_age_days` 跳过的体积 |
| `error_count` | number | 读取/保护错误数 |

`status` 含义：

- `ok`：可清理（注意：即使体积为 0，状态仍为 `ok`，`message` 可能是“无可清理项”）。
- `needs_admin`：当前非管理员且规则 `requires_admin=true`；扫描仍会统计目标大小。
- `needs_close`：相关进程有可见窗口，或没有 `auto_close_background` 且进程在运行。
- `partial`：部分目标读取不到。
- `error`：规则展开失败或目标受保护/全部读取失败。

### TargetScan

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `path` | string | 展开后的绝对路径；通配符无匹配时为原始模式文本 |
| `exists` | bool | 路径是否存在 |
| `bytes` / `files` | number | 该目标统计 |
| `status` | string | `ok` / `missing` / `no_match` / `skipped_recent` / `protected` / `skipped_link` / `partial` / `error` |
| `message` | string | 说明 |
| `skipped_recent_bytes` | number | 因年龄跳过的大小 |
| `error_count` | number | 读取错误数 |

### Candidate 与 SuggestReport

`scan --suggest` 的 `candidates` 与 `suggest --json` 的 `candidates` 使用同一结构。`SuggestReport` 字段：

| 字段 | 说明 |
| --- | --- |
| `schema_version`、`ok`、`rules_path`、`generated_at` | 基本信息 |
| `min_bytes` | 本次使用的最小字节阈值 |
| `roots` | 本次扫描的根目录 |
| `candidates` | 候选数组（按 `bytes` 降序，最多 120 条） |

`Candidate`：

| 字段 | 说明 |
| --- | --- |
| `path` | 候选绝对路径 |
| `bytes` / `files` | 递归统计的体积/文件数 |
| `root` | 该候选所属的扫描根 |
| `reason` | 命中原因（名称关键词 / 根目录下最大的 15 项等） |
| `covered_by` | 现有规则 ID 列表：候选路径位于这些规则已展开目标内 |
| `protected` | 候选位于受保护区域，**或候选内部包含保护根**；此时不为它生成草稿 |
| `suggested_rule` | `Rule` 草稿或 `null`。草稿只是启发式：文件→`files`，目录名含 `log/temp/tmp/cache`→`contents`，其他目录→`dir`；`requires_admin` 对 `%PROGRAMDATA%`/`C:\Windows` 前缀设为 `true` |

候选筛选规则：名称命中关键词（`cache`、`caches`、`cache2`、`updater`、`update`、`log`、`logs`、`temp`、`tmp`、`crash`、`dump`、`addon`、`addons`、`playwright`、`registry`、`electron`、`cef`、`trash`）或体积排名前 15；每个候选必须达到 `--min-mb`；默认只看 `%LOCALAPPDATA%`、`%APPDATA%`、`%PROGRAMDATA%` 的直接子项，`--path` 可替换根目录。

### CleanReport

`clean --json` 的输出：

| 字段 | 说明 |
| --- | --- |
| `schema_version`、`ok`、`admin`、`rules_path`、`cleaned_at` | 基本信息 |
| `disk_before` / `disk_after` | 清理前后的 `DiskInfo` |
| `freed_bytes` | 成功删除的文件逻辑长度之和 |
| `deleted_files` | 成功删除的文件数 |
| `skipped_files` | 删除失败而跳过的文件数 |
| `rules` | RuleClean[] |
| `log_path` | 日志文件路径或 `null`（写日志失败时为 `null`） |

`RuleClean`：

| 字段 | 说明 |
| --- | --- |
| `id` / `name` | 规则标识 |
| `status` | `ok` / `partial` / `error` / `skipped_needs_admin` / `skipped_needs_close` |
| `freed_bytes` / `deleted_files` / `skipped_files` | 本条规则结果 |
| `skipped_recent_bytes` | 因年龄跳过的体积 |
| `message` | 说明（如“目标太新，已跳过”“没有可清理项”） |
| `errors` | 删除错误列表，最多 30 条 |

### 其他 JSON 输出

| 命令 | 结构 |
| --- | --- |
| `rules list --json` | `{ok, rules_path, count, rules: Rule[]}` |
| `rules validate --json` | `{ok, rules_path, count, errors: string[]}` |
| `rules add --json` | `{ok, rules_path, added: string[], replaced: string[], count}` |
| `rules remove ID --json` | `{ok, rules_path, removed: string, count}` |
| `rules reset --force --json` | `{ok, rules_path, count}` |

`Rule` 字段见 [RULES.md](RULES.md)。

## 示例：新增一条规则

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
  "enabled": true
}
```

```powershell
.\diskclean-cli.exe rules add --file .\my-app-cache.json --replace --json
.\diskclean-cli.exe rules validate --json
.\diskclean-cli.exe scan --rule my-app-cache --json
```

## PowerShell / 引号注意

- 推荐把 JSON 写文件后用 `--file`，或 `Get-Content rule.json -Raw | .\diskclean-cli.exe rules add --file - --json`。
- 不要用 `--rule-json "..."` 在 PowerShell 中直接拼 JSON（引号会被二次解析，容易失败）。
- 输入文件带 UTF-8 BOM 也能被正确解析。

## 安全与权限提示

- `protected=true` 的候选/目标不要绕过；保护清单见 [SAFETY.md](SAFETY.md)。
- `clean --all` 只包含 `enabled=true` 的规则；`clean --rule ID` 可以显式指定 `enabled=false` 的规则。
- 需要管理员权限的规则在非管理员进程里会跳过；CLI 在选中这类规则时会自动请求 UAC，`--no-elevate` 可禁用（用于测试或只清理用户级规则）。
- 有可见窗口的应用会被跳过；`auto_close_background` 只会结束后台进程，不会关闭用户可见的程序窗口。
- 清理永久删除文件，不进入回收站；不要在未经用户明确同意时执行 `clean`。
- 所有数据都在本机处理，DiskClean 不联网、不上传扫描结果或日志。
