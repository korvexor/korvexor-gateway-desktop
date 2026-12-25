@echo off
setlocal
set "KORVEXOR_INSTALL_ROOT=%~dp0"
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -Command "$ErrorActionPreference = 'Stop'; $principal = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent()); if (!$principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { Write-Host 'Right-click Install-Codex.cmd and choose Run as administrator.'; exit 5 }; try { Add-AppxProvisionedPackage -Online -PackagePath (Join-Path $env:KORVEXOR_INSTALL_ROOT 'application.msix') -LicensePath (Join-Path $env:KORVEXOR_INSTALL_ROOT 'license.xml') -Regions all | Out-Null; try { Add-AppxPackage -RegisterByFamilyName -MainPackage 'OpenAI.Codex_2p2nqsd0c76g0' -ErrorAction Stop } catch { }; $pkg = Get-AppxPackage -Name 'OpenAI.Codex' -ErrorAction SilentlyContinue | Select-Object -First 1; if ($pkg) { Write-Host ('Installation completed and registered for current user (version ' + $pkg.Version + ').') } else { Write-Host 'Installation provisioned. Sign out and back in if Codex is not in the Start menu or Gateway Desktop.' } } catch { Write-Error $_; exit 1 }"
set "INSTALL_RESULT=%ERRORLEVEL%"
pause
exit /b %INSTALL_RESULT%
