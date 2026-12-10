@echo off
setlocal
cd /d "%~dp0"
where pwsh.exe >nul 2>nul
if errorlevel 1 (
    powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\build-windows-msi.ps1" -LocalBuild
) else (
    pwsh.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\build-windows-msi.ps1" -LocalBuild
)
set "RESULT=%ERRORLEVEL%"
if not "%RESULT%"=="0" echo Build failed. Check the error above.
pause
exit /b %RESULT%
