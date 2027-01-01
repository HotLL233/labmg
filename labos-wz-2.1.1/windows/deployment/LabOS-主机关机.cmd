@echo off
set /p confirm=确定停止 LabOS 并关闭远程主机吗？输入 YES 继续：
if /I not "%confirm%"=="YES" (
  echo 已取消。
  pause
  exit /b 0
)
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0LabOS-管理.ps1" -Action stop
shutdown.exe /s /t 10 /c "LabOS 主机关机"
