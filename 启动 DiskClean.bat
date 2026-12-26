@echo off
rem Launch DiskClean GUI. UAC will be requested once for ProgramData rules.
rem Add --no-elevate to test without elevation:  "启动 DiskClean.bat" --no-elevate
start "" "%~dp0diskclean.exe" %*
