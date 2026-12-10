param([string] $Msi, [switch] $Quiet)
$ErrorActionPreference = 'Stop'
$directory = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'com.korvexor.gateway-desktop/logs/install'
New-Item -ItemType Directory -Path $directory -Force | Out-Null
$log = Join-Path $directory ('install-' + (Get-Date -Format 'yyyyMMdd-HHmmss') + '-' + [Guid]::NewGuid().ToString('N') + '.log')
$package = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot $Msi)).Path
$arguments = @('/i', ('"' + $package + '"'), '/norestart', '/L*V!', ('"' + $log + '"'))
if ($Quiet) { $arguments += '/qn' }
$installer = Join-Path $env:SystemRoot 'System32/msiexec.exe'
$process = Start-Process -FilePath $installer -ArgumentList $arguments -PassThru -Wait
Write-Output "Installer exit code: $($process.ExitCode)"
Write-Output "Installation log: $log"
if (!$Quiet) {
    if ($process.ExitCode -notin @(0, 3010)) {
        Start-Process -FilePath (Join-Path $env:SystemRoot 'explorer.exe') -ArgumentList ('/select,"' + $log + '"')
    }
    Read-Host 'Press Enter to close'
}
exit $process.ExitCode
