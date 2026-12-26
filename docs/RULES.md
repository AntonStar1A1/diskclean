# 规则参考（rules.toml）

DiskClean 的所有删除行为都由 `rules.toml` 中的规则驱动。规则文件默认与程序同目录，可用 `DISKCLEAN_RULES` 覆盖；文件缺失时程序会写入内置的 10 条默认规则，解析失败时不会自动覆盖原文件。

## 文件结构

```toml
version = 1

[[rules]]
id = "npm-cache"
name = "npm 缓存"
description = "可选说明"
category = "package-manager"
mode = "dir"
paths = ["%LOCALAPPDATA%\\npm-cache", "%USERPROFILE%\\.npm"]
requires_admin = false
processes = []
auto_close_background = false
min_age_days = 0
enabled = true
```

顶层字段：

| 字段 | 类型 | 默认 | 说明 |
| --- | --- | --- | --- |
| `version` | 整数 | `1` | 规则文件版本；当前代码默认 1 |
| `rules` | 规则数组 | `[]`（新建时用内置默认 10 条） | 规则列表 |

规则字段（**未知字段会被拒绝**，解析严格要求字段名）：

| 字段 | 类型 | 必需/默认 | 说明 |
| --- | --- | --- | --- |
| `id` | 字符串 | 必需 | ASCII 字母/数字/`-`/`_`/`.`，大小写不敏感唯一 |
| `name` | 字符串 | 必需 | 界面显示名称 |
| `description` | 字符串 | 默认 `""` | 界面和说明用 |
| `category` | 字符串 | 默认 `""` | 分类标签（如 `browser`、`updater`） |
| `mode` | 枚举 | 必需 | `dir`、`contents`、`files` |
| `paths` | 字符串数组 | 必需，不能为空 | 支持 `%ENV%` 和 `*` / `?` 的绝对路径模式 |
| `requires_admin` | 布尔 | 默认 `false` | 需要提权才能清理 |
| `processes` | 字符串数组 | 默认 `[]` | 进程名（不带 `.exe`，小写） |
| `auto_close_background` | 布尔 | 默认 `false` | 仅有后台进程时是否自动结束后清理 |
| `min_age_days` | 非负整数 | 默认 `0` | 目标最新修改时间至少多少天前；`0` 表示不限 |
| `enabled` | 布尔 | 默认 `true` | GUI 默认勾选；`clean --all` 是否包含 |

## mode 语义

| mode | 删除对象 |
| --- | --- |
| `dir` | 删除匹配到的目录/文件**本身** |
| `contents` | 删除匹配目录里的**内容**，保留目录本身 |
| `files` | 删除匹配到的**文件**（通常路径最后一段带 `*.xlog` 等通配符） |

`files` 目标必须是文件；`contents` 目标必须是目录；`dir` 可以匹配目录或单个文件。对 `contents` 而言，`min_age_days` 按每个直接子项判断；对 `dir` / `files` 按目标自身判断。

## 路径匹配

- 路径必须是绝对路径（如 `C:\...`），支持 `%LOCALAPPDATA%`、`%APPDATA%`、`%USERPROFILE%`、`%PROGRAMDATA%`、`%TEMP%` 等环境变量；变量不存在时该规则展开失败（状态 `error`）。
- 支持单级通配符：`*` 匹配任意字符序列、`?` 匹配单个字符；**不会跨路径分隔符**，大小写不敏感。
- 字面路径（无通配符）不存在时扫描仍会列出该目标（`exists=false`、状态 `missing`）；通配符模式只返回已存在的匹配。
- 展开通配符时不会进入符号链接/联接点。
- 匹配不递归展开：要处理一个目录内部，请用 `contents` 或匹配明确的子项。

示例：

```toml
paths = ["%LOCALAPPDATA%\\*-updater"]                      # 所有 xxx-updater 目录
paths = ["%LOCALAPPDATA%\\Mozilla\\Firefox\\Profiles\\*\\cache2"]
paths = ["%APPDATA%\\Tencent\\xwechat\\log\\*.xlog"]       # 配合 mode = "files"
```

## 进程、年龄与管理员

- `processes`：例如 `["msedge"]`。清理时如果这些进程存在：
  - 有可见窗口：跳过该规则（扫描状态 `needs_close`）。
  - 仅有后台进程且 `auto_close_background=true`：自动 `taskkill /F` 结束后等待约 1.2 秒，复查后继续。
  - 否则跳过该规则。
- `min_age_days`：用目标及其内容的**最新**修改时间判断；没有时间戳时视为足够旧。`install-staging` 使用 `1`，避免误删正在进行的安装。
- `requires_admin`：非管理员时扫描状态 `needs_admin`；清理时跳过（`skipped_needs_admin`）。GUI 启动时自动提权；CLI 在选中管理员规则时自动走 UAC（除非 `--no-elevate`）。

## 保护规则

规则命中并不代表一定能删：每个待删路径都会再次经过保护检查（详见 [SAFETY.md](SAFETY.md)）。受保护路径会被拒绝并记入 `errors`；如果目标内部含受保护子路径，也会跳过这些子路径。

## 内置 10 条默认规则

| ID | 名称 | 模式 | 管理员 | 进程 | 年龄 | 路径 |
| --- | --- | --- | --- | --- | --- | --- |
| `npm-cache` | npm 缓存 | `dir` | 否 | — | 0 | `%LOCALAPPDATA%\npm-cache`、`%USERPROFILE%\.npm` |
| `electron-updater` | Electron 更新器安装包缓存 | `dir` | 否 | — | 0 | `%LOCALAPPDATA%\*-updater` |
| `install-staging` | 安装更新残留 | `dir` | 否 | — | 1 | `%LOCALAPPDATA%\Programs\.@*-aidesktop.ready-*`、`%APPDATA%\npm\node_modules\@anthropic-ai\.claude-code-*` |
| `edge-cache` | Edge 浏览器缓存 | `dir` | 否 | `msedge`（可自动结束后台） | 0 | `%LOCALAPPDATA%\Microsoft\Edge\User Data\Default\Service Worker\CacheStorage`、`...\Service Worker\ScriptCache`、`...\Code Cache`、`...\Cache` |
| `firefox-cache` | Firefox 浏览器缓存 | `dir` | 否 | `firefox`（可自动结束后台） | 0 | `%LOCALAPPDATA%\Mozilla\Firefox\Profiles\*\cache2` |
| `playwright` | Playwright 浏览器内核 | `dir` | 否 | — | 0 | `%LOCALAPPDATA%\ms-playwright` |
| `temp` | 临时文件 | `contents` | 否 | — | 0 | `%LOCALAPPDATA%\Temp`、`C:\Windows\Temp` |
| `wechat-logs` | 微信旧日志 | `files` | 否 | — | 0 | `%APPDATA%\Tencent\xwechat\log\*.xlog` |
| `wps-addons` | WPS 插件缓存 | `dir` | 否 | `wps`、`wpscloudsvr`、`wpscenter`、`et`、`wpp`、`wpspdf`、`ksolaunch`（可自动结束后台） | 0 | `%APPDATA%\kingsoft\wps\addons\pool`、`...\data` |
| `programdata` | G HUB 缓存与小米电脑管家旧更新包 | `contents` | 是 | `lghub`、`lghub_updater`（可自动结束后台） | 0 | `C:\ProgramData\LGHUB\cache`、`C:\ProgramData\Timi Personal Computing\Update` |

清理效果提示：`electron-updater` 删除后下次更新会重新下载；`playwright` 删除后需要 `npx playwright install`；`wps-addons` 下次启动 WPS 会重新下载插件；`wechat-logs` 只删除 `.xlog`，不会关闭微信也不会碰聊天记录。

## 新增 / 修改规则

### 通过 CLI

```powershell
# rule.json 示例（注意 mode 要匹配目标）
@'
{
  "id": "my-app-cache",
  "name": "MyApp 缓存",
  "description": "示例规则",
  "category": "cache",
  "mode": "contents",
  "paths": ["%LOCALAPPDATA%\\MyApp\\Cache"],
  "requires_admin": false,
  "processes": ["myapp"],
  "auto_close_background": false,
  "min_age_days": 0,
  "enabled": true
}
'@ | Set-Content my-rule.json -Encoding UTF8
.\diskclean-cli.exe rules add --file my-rule.json --replace --json
.\diskclean-cli.exe rules validate --json
.\diskclean-cli.exe scan --rule my-app-cache --json
```

### 根据 suggest 候选新增

`suggest` / `scan --suggest` 返回的每个候选包含 `suggested_rule` 草稿。审查后可通过 `rules add --file` 提交：

1. `protected=true` 的候选直接忽略，不要为它创建规则。
2. 检查 `covered_by`：已被现有规则覆盖时通常不需要新增。
3. 检查 `mode`：草稿只按名称猜测（名字含 `cache/log/temp/tmp` 的目录用 `contents`，其他目录用 `dir`，文件用 `files`），**必须人工确认**。
4. 对需要关闭的应用补充 `processes`；对更新/安装残留可设置 `min_age_days: 1`；对不确定的数据不要启用（`enabled: false`）。
5. 写入后执行 `rules validate` 和 `scan --rule ID`，确认大小和状态合理后再交给用户决定是否清理。

### 手动编辑

直接编辑 `rules.toml` 后，重启 GUI 或下次调用 CLI 即可生效；可用 `rules validate --json` 检查格式，`rules reset --force` 可恢复默认规则（会覆盖当前规则文件）。

## 校验规则（rules validate / load）

`load_rules` 和 `rules validate` 会检查：

- 顶层和规则对象不允许未知字段；
- 规则的 `id` 非空且符合字符集；
- `id` 不重复（大小写不敏感）；
- `name` 非空；
- `paths` 非空且无空字符串；
- 每条路径必须是盘符绝对路径（如 `C:\...`），拒绝 UNC/设备路径（`\\?\`、`\\.\`、`\\host\share`）、相对路径、`.`/`..` 段以及以点或空格结尾的路径段；
- 路径模式（展开环境变量后）不能指向受保护路径（如 `C:\Windows`、`C:\Users\Public`、`%USERPROFILE%\Projects`、浏览器配置等）；
- `processes` 无空字符串。

`rules validate` 不实际遍历磁盘；通配符路径的每个运行时匹配仍会在扫描/清理时再次检查保护。`rules list` 和 `rules validate` 默认只读，规则文件不存在时报错；`rules validate --init` 可显式创建默认规则文件。
