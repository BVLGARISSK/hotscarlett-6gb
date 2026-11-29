@echo off
rem HotScarlett on a 6 GB laptop card (tested: RTX 4050 Laptop 6 GB, i7-13620H, 32 GB RAM). See docs/LAPTOP-6GB.md.
rem Series S + DLSS in place of the game's own FSR4 (scene 1280x720 -> 1920x1080 output).
rem Set "game =" and "streamline =" in settings.txt first, as for Play-HotScarlett.cmd.
setlocal
cd /d "%~dp0"
set "V_6GB=VICTORY_TEXTURE_BUDGET_MB=768;VICTORY_TEXTURE_ROOM_PERCENT=80;VICTORY_CARD_BUFFERS_MB=1024;VICTORY_CARD_WINDOWS_MB=128;VICTORY_DYNAMIC_SLOTS=262144"
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\hotscarlett.ps1" -Build release -SeriesS -Dlss quality -Extra "%V_6GB%" %*
if errorlevel 1 pause
