@echo off
setlocal
set "LOGS=%LOCALAPPDATA%\com.korvexor.gateway-desktop\logs"
if not exist "%LOGS%" mkdir "%LOGS%"
explorer.exe "%LOGS%"
