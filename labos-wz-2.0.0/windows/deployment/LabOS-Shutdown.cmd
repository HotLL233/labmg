@echo off
set /p confirm=Stop LabOS and shut down this host? Type YES to continue: 
if /I not "%confirm%"=="YES" (
  echo Cancelled.
  pause
  exit /b 0
)
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0LabOS-Control.ps1" -Action stop
shutdown.exe /s /t 10 /c "LabOS host shutdown"
