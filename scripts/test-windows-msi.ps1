param([Parameter(Mandatory)][string] $Msi)

$ErrorActionPreference = 'Stop'
$package = (Resolve-Path -LiteralPath $Msi).Path
$repo = Split-Path -Parent $PSScriptRoot
$markerKey = 'HKCU:\Software\Korvexor\GatewayDesktop\Installer'
$shortcutName = 'Korvexor Gateway Desktop.lnk'
$links = @(
    (Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) $shortcutName)
    (Join-Path ([Environment]::GetFolderPath('Programs')) $shortcutName)
)
if ((Get-ItemProperty -LiteralPath $markerKey -ErrorAction SilentlyContinue).InstallPath -or
    @($links | Where-Object { Test-Path -LiteralPath $_ }).Count) {
    throw 'This verification needs a Windows account without the MSI edition installed.'
}

$testRoot = Join-Path $repo "target/msi-verification/$([Guid]::NewGuid())"
$installed = Join-Path $testRoot 'target/release'
$blocker = Join-Path $testRoot 'blocked'
$msiexec = Join-Path $env:SystemRoot 'System32/msiexec.exe'
New-Item -ItemType Directory -Force -Path $testRoot | Out-Null
Set-Content -LiteralPath $blocker -Value 'This file deliberately blocks the installation directory.' -Encoding ascii

function Invoke-TestInstaller {
    param([string] $Action, [string] $Log, [string] $Directory)

    $arguments = @($Action, ('"' + $package + '"'), '/qn', '/norestart', '/L*V', ('"' + $Log + '"'))
    if ($Directory) {
        $arguments += 'INSTALLDIR="' + $Directory + '"'
    }
    $process = Start-Process -FilePath $msiexec -ArgumentList $arguments -WindowStyle Hidden -PassThru -Wait
    $process.ExitCode
}

Push-Location -LiteralPath $repo
try {
    $blocked = Invoke-TestInstaller '/i' (Join-Path $testRoot 'blocked.log') $blocker
    if ($blocked -ne 1603) {
        throw "Expected a blocked installation to fail with 1603, got $blocked. Logs are in $testRoot."
    }
    if (@($links | Where-Object { Test-Path -LiteralPath $_ }).Count -or
        (Get-ItemProperty -LiteralPath $markerKey -ErrorAction SilentlyContinue).InstallPath) {
        throw 'The failed installation left a shortcut or registration behind.'
    }
    if (!(Test-Path -LiteralPath $blocker -PathType Leaf)) {
        throw 'The failed installation changed the blocking file.'
    }

    $result = Invoke-TestInstaller '/i' (Join-Path $testRoot 'install.log') $installed
    if ($result -ne 0) {
        throw "MSI installation failed with $result. Logs are in $testRoot."
    }
    $exe = (Resolve-Path -LiteralPath (Join-Path $installed 'korvexor-gateway-desktop.exe')).Path
    $shell = New-Object -ComObject WScript.Shell
    foreach ($path in $links) {
        if (!(Test-Path -LiteralPath $path -PathType Leaf)) {
            throw "Missing shortcut: $path"
        }
        if ($shell.CreateShortcut($path).TargetPath -ne $exe) {
            throw "Shortcut does not point at the installed application: $path"
        }
    }
    $application = Start-Process -FilePath $links[0] -PassThru -WindowStyle Hidden
    try {
        $deadline = [DateTime]::UtcNow.AddSeconds(12)
        do {
            $application.Refresh()
            if ($application.HasExited -or $application.MainWindowTitle -eq 'Korvexor Gateway') { break }
            Start-Sleep -Milliseconds 200
        } while ([DateTime]::UtcNow -lt $deadline)
        if ($application.HasExited -or $application.MainWindowTitle -ne 'Korvexor Gateway') {
            throw 'Opening the desktop shortcut did not launch the application window.'
        }
    } finally {
        if (!$application.HasExited) {
            $null = $application.CloseMainWindow()
            if (!$application.WaitForExit(5000)) {
                Stop-Process -Id $application.Id
            }
        }
    }
    node tests/windows-webview-smoke.mjs $exe
    if ($LASTEXITCODE -ne 0) { throw 'The installed app did not pass the isolated WebView test.' }
} finally {
    Pop-Location
    if ((Get-ItemProperty -LiteralPath $markerKey -ErrorAction SilentlyContinue).InstallPath) {
        $result = Invoke-TestInstaller '/x' (Join-Path $testRoot 'uninstall.log')
        if ($result -ne 0) {
            throw "MSI cleanup failed with $result. Logs are in $testRoot."
        }
    }
}

if ((Test-Path -LiteralPath (Join-Path $installed 'korvexor-gateway-desktop.exe')) -or
    @($links | Where-Object { Test-Path -LiteralPath $_ }).Count -or
    (Get-ItemProperty -LiteralPath $markerKey -ErrorAction SilentlyContinue).InstallPath) {
    throw 'Uninstall left an application file, shortcut, or registration behind.'
}

Write-Output "MSI rollback, install, shortcuts, launch, and uninstall verified. Logs are in $testRoot."
