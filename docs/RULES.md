# 规则参考（rules.toml）

DiskClean 的所有删除行为由 `rules.toml` 驱动。默认与程序同目录，可用 `DISKCLEAN_RULES` 覆盖；文件缺失时程序会写入内置 24 条默认规则，解析失败不会覆盖原文件。修改/写入规则前会自动备份旧文件为 `rules.toml.bak-<时间>`。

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
risk = "low"
rebuild_note = "下次 npm install/npx 会重新下载所需包"
tested_app_version = "npm"
last_verified = "2026-12-26"
```

顶层字段：`version`（默认 1）、`rules`（规则数组）。

| 字段 | 类型 | 必需/默认 | 说明 |
| --- | --- | --- | --- |
| `id` | 字符串 | 必需 | ASCII 字母/数字/`-`/`_`/`.`，大小写不敏感唯一 |
| `name` | 字符串 | 必需 | 界面显示名称 |
| `description` | 字符串 | 默认 `""` | 界面说明 |
| `category` | 字符串 | 默认 `""` | 分类（browser/updater/…） |
| `mode` | 枚举 | 必需 | `dir` / `contents` / `files` |
| `paths` | 字符串数组 | 必需 | 盘符绝对路径模式，`%ENV%` 与单级 `*`/`?` |
| `requires_admin` | 布尔 | 默认 `false` | 需要提权 |
| `processes` | 字符串数组 | 默认 `[]` | 进程名（小写、不带 `.exe`）；关键系统进程禁止写入 |
| `auto_close_background` | 布尔 | 默认 `false` | 仅后台进程时允许结束；仍需界面勾选/CLI `--auto-close` |
| `min_age_days` | 非负整数 | 默认 `0` | 最新修改时间至少 N 天前；`0` 不限 |
| `enabled` | 布尔 | 默认 `true` | GUI 默认勾选，且 `clean --all` 包含 |
| `risk` | 字符串 | 默认 `""` | `low`/`medium`/`high`，信息性元数据，GUI 显示 |
| `rebuild_note` | 字符串 | 默认 `""` | 删除后影响/重建说明 |
| `tested_app_version` | 字符串 | 默认 `""` | 验证时的软件版本（信息性） |
| `last_verified` | 字符串 | 默认 `""` | 最近验证日期（信息性） |

规则文件严格解析：未知字段会报错。

## mode 语义

| mode | 删除对象 |
| --- | --- |
| `dir` | 删除匹配到的目录/文件本身 |
| `contents` | 删除匹配目录里的内容，保留目录 |
| `files` | 删除匹配到的文件（目标必须是文件，同名目录不会被递归删除） |

`min_age_days`：`dir`/`files` 按目标自身最新 mtime；`contents` 按每个直接子项判断。

## 路径匹配与校验

- 必须是盘符绝对路径（如 `C:\...`）；支持 `%LOCALAPPDATA%`、`%APPDATA%`、`%USERPROFILE%`、`%PROGRAMDATA%`、`%TEMP%` 等环境变量；缺失环境变量会让规则展开失败（状态 `error`）。
- 支持单级通配符 `*` 和 `?`（不跨 `\`，大小写不敏感）。
- 拒绝 UNC/设备路径（`\\?\`、`\\.\`、`\\host\share`）、相对路径、`.`/`..` 段、以点或空格结尾的路径段；规则不能指向受保护路径。
- 字面路径不存在时扫描会列出 `missing`；通配符模式只返回已存在匹配；展开通配符时不进入 reparse point。

## 进程、年龄、管理员

- `processes` 匹配时：有可见窗口 → 跳过（`needs_close`）；仅有后台进程且界面勾选“自动结束后台进程”/CLI `--auto-close`/规则 `auto_close_background=true` → 使用 `taskkill /F` 结束后等 1.2 秒复查；否则跳过。
- 关键系统进程（`csrss`、`wininit`、`services`、`lsass`、`winlogon`、`svchost`、`explorer` 等）永远不允许被规则引用或结束。
- `requires_admin`：非管理员时扫描 `needs_admin`、清理 `skipped_needs_admin`；GUI 启动时不提权，确认清理管理员规则时才弹 UAC；CLI 在选中时自动 UAC（除非 `--no-elevate`）。
- `enabled`：GUI 默认勾选状态；`clean --all` 只包含 `enabled=true`。**默认只有 npm-cache、temp、edge-cache、firefox-cache 为 true**；其余 20 条默认关闭，需要用户显式勾选或 `--rule`。

## 内置 24 条默认规则

| ID | 名称 | 模式 | 默认勾选 | 风险 | 管理员 | 年龄 | 路径 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `npm-cache` | npm 缓存 | `dir` | ✅ | low | 否 | 0 | `%LOCALAPPDATA%\npm-cache`、`%USERPROFILE%\.npm` |
| `electron-updater` | Electron 更新器安装包缓存 | `dir` | ❌ | medium | 否 | 1 | `%LOCALAPPDATA%\*-updater` |
| `install-staging` | 安装更新残留 | `dir` | ❌ | medium | 否 | 1 | `%LOCALAPPDATA%\Programs\.@*-aidesktop.ready-*`、`%APPDATA%\npm\node_modules\@anthropic-ai\.claude-code-*` |
| `edge-cache` | Edge 浏览器缓存 | `dir` | ✅ | low | 否 | 0 | `%LOCALAPPDATA%\Microsoft\Edge\User Data\Default\...` 4 个缓存目录 |
| `firefox-cache` | Firefox 浏览器缓存 | `dir` | ✅ | low | 否 | 0 | `%LOCALAPPDATA%\Mozilla\Firefox\Profiles\*\cache2` |
| `playwright` | Playwright 浏览器内核 | `dir` | ❌ | high | 否 | 0 | `%LOCALAPPDATA%\ms-playwright` |
| `temp` | 临时文件 | `contents` | ✅ | low | 否 | 1 | `%LOCALAPPDATA%\Temp`、`C:\Windows\Temp` |
| `wechat-logs` | 微信旧日志 | `files` | ❌ | low | 否 | 0 | `%APPDATA%\Tencent\xwechat\log\*.xlog` |
| `wps-addons` | WPS 插件缓存 | `dir` | ❌ | medium | 否 | 0 | `%APPDATA%\kingsoft\wps\addons\pool`、`...\data` |
| `programdata` | G HUB 缓存与小米电脑管家旧更新包 | `contents` | ❌ | medium | 是 | 0 | `C:\ProgramData\LGHUB\cache`、`C:\ProgramData\Timi Personal Computing\Update` |
| `chrome-cache` | Google Chrome 浏览器缓存 | `dir` | ❌ | low | 否 | 0 | `%LOCALAPPDATA%\Google\Chrome\User Data\*\Cache`、`...\Code Cache`、`...\GPUCache`、`...\Service Worker\CacheStorage`、`...\Service Worker\ScriptCache`、`...\GrShaderCache`、`...\ShaderCache` |
| `brave-cache` | Brave 浏览器缓存 | `dir` | ❌ | low | 否 | 0 | `%LOCALAPPDATA%\BraveSoftware\Brave-Browser\User Data\*\Cache`、`...\Code Cache`、`...\GPUCache`、`...\Service Worker\CacheStorage`、`...\Service Worker\ScriptCache`、`...\GrShaderCache`、`...\ShaderCache` |
| `vivaldi-cache` | Vivaldi 浏览器缓存 | `dir` | ❌ | low | 否 | 0 | `%LOCALAPPDATA%\Vivaldi\User Data\*\Cache`、`...\Code Cache`、`...\GPUCache`、`...\Service Worker\CacheStorage`、`...\Service Worker\ScriptCache`、`...\GrShaderCache`、`...\ShaderCache` |
| `opera-cache` | Opera 浏览器缓存 | `dir` | ❌ | low | 否 | 0 | `%LOCALAPPDATA%\Opera Software\Opera *\Cache`、`...\Code Cache`、`...\GPUCache`、`...\Service Worker\CacheStorage`、`...\Service Worker\ScriptCache`、`...\GrShaderCache`、`...\ShaderCache` |
| `discord-cache` | Discord 缓存 | `dir` | ❌ | low | 否 | 0 | `%APPDATA%\discord\Cache`、`...\Code Cache`、`...\GPUCache`、`...\Service Worker\CacheStorage`、`...\Service Worker\ScriptCache`、`...\Partitions\*\Cache`、`...\Partitions\*\Code Cache`、`...\Partitions\*\GPUCache` |
| `slack-cache` | Slack 缓存 | `dir` | ❌ | low | 否 | 0 | `%APPDATA%\Slack\Cache`、`...\Code Cache`、`...\GPUCache`、`...\Service Worker\CacheStorage`、`...\Service Worker\ScriptCache`、`...\Partitions\*\Cache`、`...\Partitions\*\Code Cache`、`...\Partitions\*\GPUCache` |
| `wechat-web-cache` | 微信内置浏览器缓存 | `dir` | ❌ | low | 否 | 0 | `%APPDATA%\Tencent\xwechat\radium\web\profiles\*\Cache`、`...\Code Cache`、`...\GPUCache`、`...\DawnGraphiteCache`、`...\DawnWebGPUCache`、`...\Service Worker\CacheStorage`、`...\Service Worker\ScriptCache` |
| `vscode-cache` | VS Code 缓存 | `dir` | ❌ | low | 否 | 0 | `%APPDATA%\Code\Cache`、`...\Code Cache`、`...\GPUCache`、`...\CachedData`、`...\CachedExtensionVSIXs`、`...\DawnCache`、`...\DawnGraphiteCache`、`...\DawnWebGPUCache`、`...\Service Worker\CacheStorage`、`...\Service Worker\ScriptCache` |
| `jetbrains-cache` | JetBrains IDE 缓存 | `dir` | ❌ | medium | 否 | 0 | `%LOCALAPPDATA%\JetBrains\*\caches`、`...\index`、`...\jcef_cache`、`...\log`、`...\full-line` |
| `cargo-cache` | Cargo 下载缓存 | `dir` | ❌ | medium | 否 | 0 | `%USERPROFILE%\.cargo\registry\cache`、`%USERPROFILE%\.cargo\registry\src` |
| `pnpm-store` | pnpm 全局存储 | `contents` | ❌ | medium | 否 | 0 | `%LOCALAPPDATA%\pnpm\store` |
| `python-cache` | Python 包管理器缓存（pip / uv） | `dir` | ❌ | low | 否 | 0 | `%LOCALAPPDATA%\pip\cache`、`%LOCALAPPDATA%\uv\cache` |
| `shader-cache` | DirectX / NVIDIA 着色器缓存 | `contents` | ❌ | low | 否 | 0 | `%LOCALAPPDATA%\D3DSCache`、`%LOCALAPPDATA%\NVIDIA\DXCache`、`%LOCALAPPDATA%\NVIDIA\GLCache` |
| `delivery-optimization` | Windows 交付优化缓存 | `contents` | ❌ | medium | 是 | 0 | `%SystemRoot%\ServiceProfiles\NetworkService\AppData\Local\Microsoft\Windows\DeliveryOptimization\Cache` |

默认勾选的安全子集（npm、temp、Edge、Firefox）来自建议：降低首次启动“全选 + 永久删除”的信任门槛。Playwright、WPS、ProgramData 等默认不勾，需用户确认后使用。

新增的浏览器、聊天/办公工具、IDE、包管理器和系统缓存规则全部默认关闭。VS Code、JetBrains、Cargo、pnpm、微信内置 WebView、D3DSCache 等本机路径已用只读 `scan` 确认；Chrome、Brave、Vivaldi、Opera、Discord、Slack 等本机未安装软件采用公开文档路径，启用前请先运行 `diskclean-cli scan --rule <id> --json` 复核命中范围。

参考来源：[NVIDIA 着色器缓存说明](https://nvidia.custhelp.com/app/answers/detail/a_id/5735/~/deleting-nvidia-shader-cache-files)、[Microsoft Q&A：Delivery Optimization Cache](https://learn.microsoft.com/en-au/answers/questions/5855012/cache-folder-is-taking-too-much-space-on-c)、[pip caching](https://pip.pypa.io/en/stable/topics/caching/)、[VS Code 缓存清理工具](https://github.com/xiaoniu142857/vscode-cache-clean)、[JetBrains 缓存安全边界说明](https://github.com/CoreyLyn/Foal/issues/206)、[Chrome 缓存路径说明](https://www.vicarius.io/vsociety/posts/clear-google-chrome-browser-cache-browser-management)、[Slack 缓存清理记录](https://github.com/MoscaDotTo/Winapp2/issues/813)、[微信存储与缓存说明](https://mole.fit/zh/windows/blog/wechat-storage-windows)。

有意未加入：Maven `%USERPROFILE%\.m2\repository`（混合远程依赖和本地 `mvn install` 产物）、微信聊天/媒体目录（`radium\users` 等）、QQ/TIM 用户数据、Windows Update `SoftwareDistribution\Download`（服务锁和更新状态风险）、Steam 库路径（通常不在 C 盘且需单独配置）。

## 新增 / 修改规则

```powershell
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
  "min_age_days": 1,
  "enabled": false,
  "risk": "medium",
  "rebuild_note": "按需重新生成",
  "tested_app_version": "",
  "last_verified": ""
}
'@ | Set-Content my-rule.json -Encoding UTF8
.\diskclean-cli.exe rules add --file my-rule.json --replace --json
.\diskclean-cli.exe rules validate --json
.\diskclean-cli.exe scan --rule my-app-cache --json
```

`suggest`/`scan --suggest` 的 `suggested_rule` 草稿默认 `enabled=false`、`risk="medium"`；写入前必须复核 `protected`、`covered_by`、`mode`、`processes`、`min_age_days`。

### 备份、导出与导入

- `rules add/remove/reset/import` 写文件前自动复制旧规则为 `rules.toml.bak-<时间>`，返回 `backup_path`。
- `diskclean-cli rules export --file rules-export.toml --json` 导出当前规则。
- `diskclean-cli rules import --file rules-export.toml --replace --json` 导入（支持 TOML/JSON）。

### 校验（rules validate / load）

`load_rules`/`rules validate` 检查：未知字段、id 字符集/唯一、name 非空、paths 非空、路径必须是盘符绝对路径且非 UNC/设备/`..`/尾点、展开环境变量后不能指向受保护路径、processes 非空且非关键系统进程。通配符路径的每个运行时匹配仍会在扫描/清理时检查保护；`rules validate` 不实际遍历磁盘（只检查路径模式和受保护语义）。`rules list`/`validate` 默认只读，`rules validate --init` 才创建默认规则。
