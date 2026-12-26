---
name: 规则建议
about: 建议新增或修正清理规则
title: "[Rule] "
labels: rule
---

## 目标软件

- 软件名与版本：
- 缓存/日志目录用途：
- 删除后是否会自动重建/需要重新下载：
- 是否影响已安装程序、登录状态或聊天记录：

## 路径模式

```toml
# 请使用 %LOCALAPPDATA%、%APPDATA%、%USERPROFILE% 等环境变量，不要贴真实用户名
```

- 建议 mode：`dir` / `contents` / `files`
- 相关进程（不带 .exe）： 
- 建议 `min_age_days`：
- 风险等级（low/medium/high）：

## 验证

- `scan --rule <id> --json` 的结果（脱敏）：
- 是否已在真实 Windows 上验证：
