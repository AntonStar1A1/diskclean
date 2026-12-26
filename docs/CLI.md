# 命令行参考（diskclean-cli）

`diskclean-cli.exe` 是 DiskClean 的命令行和 AI 接口。所有实际执行清理的命令都必须显式传 `--yes`；只读命令（`scan` / `suggest` / `rules list` / `rules validate`）可以随时运行。

## 约定

| 项目 | 说明 |
| --- | --- |
| 程序 | `diskclean-cli.exe`（与 `diskclean.exe` 放在同一目录） |
| JSON 输出 | 加 `--json` 时 stdout 输出纯 JSON（pretty-printed），错误输出 `{"ok":false,"error":"..."}` |
| 人类可读输出 | 不带 `--json` 时正常内容写 stdout，错误写 stderr |
| `rules path` | 总是直接打印规则文件路径，不接受 `--json` |
| 退出码 | `0` 成功；`1` 仅 `rules validate` 校验失败；`2` 用法/运行错误（含未知规则、缺少 `--yes` 等） |
| 清理部分失败 | `clean` 命令本身仍返回 `0`，逐条结果看 `rules[].status` / `errors` |

### 环境变量

| 变量 | 作用 | 默认 |
| --- | --- | --- |
| `DISKCLEAN_RULES` | 指定 `rules.toml` 路径 | 程序同目录 `rules.toml` |
| `DISKCLEAN_LOG_DIR` | 指定清理日志目录 | 程序同目录 `logs\` |

## 全局命令

```bat
diskclean-cli.exe help
diskclean-cli.exe --help
diskclean-cli.exe -h
diskclean-cli.exe version
```

## scan —— 扫描规则目标（只读）

```bat
diskclean-cli.exe scan [--suggest] [--min-mb N] [--rule ID]... [--json]
```

| 参数 | 说明 |
| --- | --- |
| `--suggest` | 同时执行候选发现，在报告里增加 `candidates` / `candidates_min_bytes` |
| `--min-mb N` | 候选最小体积，单位 MB（默认 `50`，可为 `0`）；仅与 `--suggest` 一起使用 |
| `--rule ID` | 只扫描指定规则；支持逗号分隔或重复参数，大小写不敏感精确匹配；包含未知 ID 会报错。不指定则扫描所有规则（包括 `enabled=false` 的规则） |
| `--json` | 输出 JSON，字段见 [AI.md](AI.md#scanreport) |

扫描默认并行执行各规则；会读取磁盘可用空间、每条规则的目标路径、大小和文件数、占用进程、以及 `needs_admin` / `needs_close` 等状态。它不会修改任何文件。

### 常见示例

```bat
:: 全部规则，JSON
diskclean-cli.exe scan --json

:: 只扫描两条规则
diskclean-cli.exe scan --rule npm-cache --rule edge-cache --json

:: 扫描 + 候选发现（默认最小 50 MB）
diskclean-cli.exe scan --suggest --min-mb 50 --json
```

## suggest —— 候选目录发现（只读）

```bat
diskclean-cli.exe suggest [--min-mb N] [--path DIR]... [--json]
```

| 参数 | 说明 |
| --- | --- |
| `--min-mb N` | 候选最小体积（MB，默认 `50`） |
| `--path DIR` | 指定要查看的父目录；可重复。不指定时默认查看 `%LOCALAPPDATA%`、`%APPDATA%`、`%PROGRAMDATA%` 的直接子项 |
| `--json` | 输出 `SuggestReport` JSON，见 [AI.md](AI.md#suggestreport) |

行为要点：

- 只统计每个根目录的直接子项（目录递归求大小，文件用自身大小）。
- 名称命中关键词（`cache`、`cache2`、`updater`、`update`、`log`、`temp`、`tmp`、`crash`、`dump`、`addon`、`addons`、`playwright`、`registry`、`electron`、`cef`、`trash`）或体积进入前 15 的项会进入候选；最终最多返回 120 条，按体积降序。
- `protected=true` 的候选位于保护区域，或候选内部包含保护根；这类候选不会生成 `suggested_rule`。
- `suggested_rule` 是草稿：需要人工/AI 复核 `mode`、`processes`、`min_age_days`、`requires_admin` 等后再 `rules add`。
- 会递归统计目录体积，耗时取决于数据量；本机 500 MB 阈值约 9 秒。

示例：

```bat
diskclean-cli.exe suggest --min-mb 200 --json
diskclean-cli.exe suggest --path "%LOCALAPPDATA%\Microsoft" --min-mb 50 --json
```

## clean —— 执行清理（会永久删除）

```bat
diskclean-cli.exe clean --all --yes [--json] [--no-auto-close] [--no-elevate]
diskclean-cli.exe clean --rule ID[,ID...] --yes [--json] [--no-auto-close] [--no-elevate]
```

| 参数 | 说明 |
| --- | --- |
| `--all` | 清理所有 `enabled=true` 的规则；不能与 `--rule` 同时使用 |
| `--rule ID[,ID...]` | 指定规则 ID（逗号分隔，也可重复 `--rule`）；显式指定时可用 `enabled=false` 的规则 |
| `--yes` | **必需**，确认执行清理；缺少时返回错误并且不删除任何文件 |
| `--json` | 输出 `CleanReport` JSON，见 [AI.md](AI.md#cleanreport) |
| `--no-auto-close` | 不结束后台进程；相关进程存在时跳过对应规则 |
| `--no-elevate` | 不请求 UAC；需要管理员权限的规则会被跳过（`skipped_needs_admin`） |

流程：

1. 从 `DISKCLEAN_RULES` 或程序目录读取 `rules.toml`。
2. 选择规则：`--all` 只取 `enabled=true`；`--rule` 按 ID 精确匹配（忽略大小写）。
3. 非管理员且选中规则里有 `requires_admin=true`、且没有 `--no-elevate` 时：写临时请求文件，通过 `ShellExecuteW("runas")` 以隐藏窗口启动 `diskclean-cli.exe __elevated-clean <req> <res>`，等待结果（最长 900 秒），再把结果 JSON 原样返回。
4. 普通清理时按规则顺序执行：检查管理员 → 检查进程（可见窗口跳过；仅后台且 `auto_close_background=true` 时用 `taskkill /F` 结束后等 1.2 秒再复查）→ 展开路径 → 逐目标校验保护 → 按 `mode` 删除。
5. 删除中的占用/权限错误记录到 `errors`（每条规则最多保留 30 条）并计入 `skipped_files` / `partial`；不会中断其他规则。
6. 生成 `logs\clean-YYYYMMDD-HHMMSS-mmm-pid.json`，返回的 `log_path` 为路径；写日志失败时 `log_path` 为 `null`。

示例：

```bat
diskclean-cli.exe clean --all --yes --json
diskclean-cli.exe clean --rule npm-cache,edge-cache --yes --json
diskclean-cli.exe clean --rule temp --yes --no-elevate --json
```

> 清理不可恢复（不进入回收站）。GUI 的一键清理没有二次确认弹窗；CLI 通过 `--yes` 强制确认。调用方应确认用户已明确同意。

## rules —— 规则管理

```bat
diskclean-cli.exe rules list [--json]
diskclean-cli.exe rules path
diskclean-cli.exe rules validate [--init] [--json]
diskclean-cli.exe rules add --file RULE.json|- | --rule-json 'RULE_JSON' [--replace] [--json]
diskclean-cli.exe rules remove ID [--json]
diskclean-cli.exe rules reset --force [--json]
```

| 子命令 | 说明 |
| --- | --- |
| `list` | 列出规则；默认只读，规则文件不存在时报错，不会自动创建；`--json` 返回 `{ok,rules_path,count,rules}` |
| `path` | 打印当前规则文件路径（不考虑 `--json`） |
| `validate` | 解析并校验规则文件；默认只读，文件不存在时报错；加 `--init` 才创建默认规则。失败时退出码 `1`，`--json` 返回 `{ok:false,errors:[...]}` |
| `add` | 从 `--file FILE`、`--file -`（标准输入）或 `--rule-json` 读取 JSON；支持单条规则、数组或 RuleFile；`--replace` 覆盖同 ID 规则，否则同 ID 报错；写回前校验 |
| `remove` | 按 ID（忽略大小写）删除规则；不存在时报错 |
| `reset` | 必须带 `--force`，恢复内置 10 条默认规则并覆盖当前规则文件 |

JSON 输入支持 UTF-8 BOM；在 PowerShell 中建议用 `--file` / 管道而不是 `--rule-json`，避免引号二次解析。

```powershell
# 推荐：把 JSON 写到文件再用 --file
.\diskclean-cli.exe rules add --file .\new-rule.json --replace --json

# 或者 stdin
Get-Content .\new-rule.json -Raw | .\diskclean-cli.exe rules add --file - --json
```

规则字段和语义见 [RULES.md](RULES.md)。
