@echo off
rem HotScarlett: double-click to play. Settings: settings.txt (made on the first start).
rem The first start builds the program and translates the shaders: it takes a while, once.
setlocal
cd /d "%~dp0"
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\hotscarlett.ps1" %*
if errorlevel 1 pause
