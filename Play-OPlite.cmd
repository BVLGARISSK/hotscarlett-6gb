@echo off
rem OP-lite: start the game with the best settings. Usage: Play-OPlite.cmd "D:\Games\YourGameFolder"
cd /d "%~dp0"
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\play-best.ps1" -Game "%~1"
