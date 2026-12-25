@echo off
setlocal
set "LOGS=%LOCALAPPDATA%\korvexor\logs"
if not exist "%LOGS%" mkdir "%LOGS%"
"%SystemRoot%\explorer.exe" "%LOGS%"
