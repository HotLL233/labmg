@echo off
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0LabOS-Control.ps1" -Action restart
pause
