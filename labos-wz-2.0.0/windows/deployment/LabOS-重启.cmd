@echo off
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0LabOS-管理.ps1" -Action restart
pause
