param(
    [Parameter(Mandatory)][string] $Msi,
    [string] $OlderMsi,
    [string] $WixDirectory = (Join-Path $env:LOCALAPPDATA 'tauri/WixTools314')
)

$ErrorActionPreference = 'Stop'
$package = (Resolve-Path -LiteralPath $Msi).Path
$previousPackage = if ($OlderMsi) { (Resolve-Path -LiteralPath $OlderMsi).Path }
$activePackage = $package
$repo = Split-Path -Parent $PSScriptRoot
$markerKey = 'HKCU:\Software\Korvexor\GatewayDesktop\Installer'
$shortcutName = 'Korvexor Gateway Desktop.lnk'
$links = @(
    (Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) $shortcutName)
    (Join-Path ([Environment]::GetFolderPath('Programs')) $shortcutName)
)
$uninstallLink = Join-Path ([Environment]::GetFolderPath('Programs')) 'Uninstall Korvexor Gateway Desktop.lnk'
$allLinks = @($links) + $uninstallLink
if ((Get-ItemProperty -LiteralPath $markerKey -ErrorAction SilentlyContinue).InstallPath -or
    @($allLinks | Where-Object { Test-Path -LiteralPath $_ }).Count) {
    throw 'This verification needs a Windows account without the MSI edition installed.'
}

$testRoot = Join-Path $repo "target/msi-verification/$([Guid]::NewGuid())"
$installed = Join-Path $testRoot 'target/release'
$blocker = Join-Path $testRoot 'blocked'
$msiexec = Join-Path $env:SystemRoot 'System32/msiexec.exe'
New-Item -ItemType Directory -Force -Path $testRoot | Out-Null
Set-Content -LiteralPath $blocker -Value 'This file deliberately blocks the installation directory.' -Encoding ascii

function Invoke-TestInstaller {
    param([string] $Action, [string] $Log, [string] $Directory, [string] $Installer = $package)

    $arguments = @($Action, ('"' + $Installer + '"'), '/qn', '/norestart', '/L*V', ('"' + $Log + '"'),
        'GATEWAY_REMOVE_DATA=1')
    if ($Directory) {
        $arguments += 'INSTALLDIR="' + $Directory + '"'
    }
    $process = Start-Process -FilePath $msiexec -ArgumentList $arguments -WindowStyle Hidden -PassThru -Wait
    $process.ExitCode
}

function Test-CleanupFixtures {
    $sdk = Join-Path $WixDirectory 'sdk'
    if (!(Test-Path -LiteralPath $sdk -PathType Container)) {
        $sdk = Join-Path (Split-Path -Parent (Resolve-Path -LiteralPath $WixDirectory).Path) 'sdk'
    }
    $dtf = Join-Path $sdk 'Microsoft.Deployment.WindowsInstaller.dll'
    $csc = Join-Path $env:SystemRoot 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
    $runnerSource = Join-Path $testRoot 'GatewayDataFixtures.cs'
    $runner = Join-Path $testRoot 'GatewayDataFixtures.exe'
    Copy-Item -LiteralPath $dtf -Destination $testRoot
    @'
using System;
using System.IO;

static class GatewayDataFixtures
{
    static int Main(string[] args)
    {
        string roaming = Path.Combine(args[0], "roaming");
        string local = Path.Combine(args[0], "local");
        string codex = Path.Combine(args[0], "codex");
        string record = Path.Combine(roaming, "codex-lifecycle.json");
        string config = Path.Combine(codex, "config.toml");
        string journal = Path.Combine(codex, ".korvexor-desktop.json");
        string policy = Path.Combine(roaming, "claude-windows-policy.json");
        string webview = Path.Combine(local, "EBWebView");
        Directory.CreateDirectory(roaming);
        Directory.CreateDirectory(codex);
        Directory.CreateDirectory(webview);
        File.WriteAllText(Path.Combine(webview, "cache"), "Gateway Desktop fixture");
        File.WriteAllText(config, "model = 'unrelated'");

        File.WriteAllText(record, "{\"phase\":\"restore_restart\",\"restart\":\"pending\",\"manual_import_confirmed\":false,\"verification\":null}");
        Check(!GatewayDataActions.CanRemoveFiles(roaming, local, codex), "pending lifecycle");
        File.WriteAllText(record, "{\"phase\":\"idle\",\"restart\":\"completed\",\"manual_import_confirmed\":false,\"verification\":null}");
        File.WriteAllText(config, "model_provider = 'korvexor'");
        Check(!GatewayDataActions.CanRemoveFiles(roaming, local, codex), "active Codex integration without a journal");
        File.WriteAllText(config, "model = 'unrelated'");
        File.WriteAllText(journal, "rollback fixture");
        Check(!GatewayDataActions.CanRemoveFiles(roaming, local, codex), "Codex rollback");
        File.Delete(journal);
        File.WriteAllText(policy, "rollback fixture");
        Check(!GatewayDataActions.CanRemoveFiles(roaming, local, codex), "Claude rollback record");
        File.Delete(policy);

        Check(GatewayDataActions.CanRemoveFiles(roaming, local, codex), "settled local data");
        GatewayDataActions.RemoveData(roaming, local, false);
        Check(!Directory.Exists(roaming) && !Directory.Exists(local), "app-owned directories removed");
        Check(File.ReadAllText(config) == "model = 'unrelated'", "Codex config unchanged");
        return 0;
    }

    private static void Check(bool assertion, string scenario)
    {
        if (!assertion) throw new InvalidOperationException(scenario);
    }
}
'@ | Set-Content -LiteralPath $runnerSource -Encoding utf8
    & $csc /nologo "/out:$runner" "/reference:$dtf" /reference:System.Web.Extensions.dll $runnerSource (Join-Path $repo 'packaging/windows/gateway-data-actions.cs')
    if ($LASTEXITCODE -ne 0) { throw 'Unable to compile isolated cleanup fixture.' }
    & $runner $testRoot
    if ($LASTEXITCODE -ne 0) { throw 'Isolated cleanup fixture failed.' }
}

Push-Location -LiteralPath $repo
try {
    Test-CleanupFixtures
    $blocked = Invoke-TestInstaller '/i' (Join-Path $testRoot 'blocked.log') $blocker
    if ($blocked -ne 1603) {
        throw "Expected a blocked installation to fail with 1603, got $blocked. Logs are in $testRoot."
    }
    if (@($allLinks | Where-Object { Test-Path -LiteralPath $_ }).Count -or
        (Get-ItemProperty -LiteralPath $markerKey -ErrorAction SilentlyContinue).InstallPath) {
        throw 'The failed installation left a shortcut or registration behind.'
    }
    if (!(Test-Path -LiteralPath $blocker -PathType Leaf)) {
        throw 'The failed installation changed the blocking file.'
    }

    if ($previousPackage) { $activePackage = $previousPackage }
    $result = Invoke-TestInstaller '/i' (Join-Path $testRoot 'install.log') $installed $activePackage
    if ($result -ne 0) {
        throw "MSI installation failed with $result. Logs are in $testRoot."
    }
    if ($previousPackage) {
        $upgradeLog = Join-Path $testRoot 'upgrade.log'
        $result = Invoke-TestInstaller '/i' $upgradeLog
        if ($result -ne 0) { throw "MSI upgrade failed with $result. Log is in $upgradeLog." }
        $activePackage = $package
        if (!(Select-String -LiteralPath $upgradeLog -SimpleMatch 'PROPERTY CHANGE: Adding WIX_UPGRADE_DETECTED property' -Quiet)) {
            throw 'The upgrade did not detect the previous product.'
        }
        if ((Get-ItemProperty -LiteralPath $markerKey).InstallPath.TrimEnd('\') -ne $installed) {
            throw 'The upgrade changed the credential helper installation path.'
        }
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
    $uninstall = $shell.CreateShortcut($uninstallLink)
    if (!(Test-Path -LiteralPath $uninstallLink -PathType Leaf) -or
        $uninstall.TargetPath -ne $msiexec -or
        $uninstall.Arguments -notmatch '^/x \{[A-Fa-f0-9-]+\} /qf$') {
        throw 'The Start menu does not provide the full removal wizard.'
    }
    $savedWebview = $env:WEBVIEW2_USER_DATA_FOLDER
    try {
        $env:WEBVIEW2_USER_DATA_FOLDER = Join-Path $testRoot 'shortcut-webview'
        $application = Start-Process -FilePath $links[0] -PassThru -WindowStyle Hidden
    } finally {
        $env:WEBVIEW2_USER_DATA_FOLDER = $savedWebview
    }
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
        $uninstallLog = Join-Path $testRoot 'uninstall.log'
        $result = Invoke-TestInstaller '/x' $uninstallLog -Installer $activePackage
        if ($result -ne 0) {
            throw "MSI cleanup failed with $result. Logs are in $testRoot."
        }
        if (Select-String -LiteralPath $uninstallLog -Pattern 'Action start .*: RemoveGatewayData\.' -Quiet) {
            throw 'Quiet removal unexpectedly ran the optional data cleanup action.'
        }
    }
}

if ((Test-Path -LiteralPath (Join-Path $installed 'korvexor-gateway-desktop.exe')) -or
    @($allLinks | Where-Object { Test-Path -LiteralPath $_ }).Count -or
    (Get-ItemProperty -LiteralPath $markerKey -ErrorAction SilentlyContinue).InstallPath) {
    throw 'Uninstall left an application file, shortcut, or registration behind.'
}

Write-Output "MSI rollback, install, shortcuts, launch, quiet uninstall, and isolated data cleanup verified. Logs are in $testRoot."
if ($previousPackage) { Write-Output 'Major upgrade verified.' }
