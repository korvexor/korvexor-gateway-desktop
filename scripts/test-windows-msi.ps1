param(
    [Parameter(Mandatory)][string] $Msi,
    [string] $OlderMsi,
    [string] $LegacyMsi,
    [string] $SameVersionMsi,
    [switch] $NativeWindowSmoke,
    [string] $WixDirectory = (Join-Path $env:LOCALAPPDATA 'tauri/WixTools314')
)

$ErrorActionPreference = 'Stop'
$package = (Resolve-Path -LiteralPath $Msi).Path
$previousPackage = if ($OlderMsi) { (Resolve-Path -LiteralPath $OlderMsi).Path }
$legacyPackage = if ($LegacyMsi) { (Resolve-Path -LiteralPath $LegacyMsi).Path }
$sameVersionPackage = if ($SameVersionMsi) { (Resolve-Path -LiteralPath $SameVersionMsi).Path }
$activePackage = $package
$defaultDirectory = Join-Path $env:ProgramFiles 'Korvexor Gateway'
$repo = Split-Path -Parent $PSScriptRoot
$markerKey = 'HKLM:\Software\Korvexor\GatewayDesktop\Installer'
$legacyKey = 'HKCU:\Software\Korvexor\GatewayDesktop\Installer'
$appsKey = 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\KorvexorGatewayDesktop'
$shortcutName = 'Korvexor Gateway.lnk'
$commonPrograms = [Environment]::GetFolderPath('CommonPrograms')
$startMenuFolder = Join-Path $commonPrograms 'Korvexor Gateway'
$links = @(
    (Join-Path ([Environment]::GetFolderPath('CommonDesktopDirectory')) $shortcutName)
    (Join-Path $startMenuFolder $shortcutName)
)
$uninstallLink = Join-Path $startMenuFolder 'Uninstall Korvexor Gateway.lnk'
$legacyTopLevelLinks = @(
    (Join-Path $commonPrograms $shortcutName)
    (Join-Path $commonPrograms 'Uninstall Korvexor Gateway.lnk')
)
$allLinks = @($links) + $uninstallLink + $legacyTopLevelLinks
$principal = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
if (!$principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'Run this machine-wide MSI verification from an elevated PowerShell.'
}
if ((Test-Path -LiteralPath $markerKey) -or (Test-Path -LiteralPath $appsKey) -or
    (Get-ItemProperty -LiteralPath $legacyKey -ErrorAction SilentlyContinue).InstallPath -or
    (Test-Path -LiteralPath $defaultDirectory) -or
    @($allLinks | Where-Object { Test-Path -LiteralPath $_ }).Count) {
    throw 'This verification needs a Windows account without the MSI edition installed.'
}

$testRoot = Join-Path $repo "target/msi-verification/$([Guid]::NewGuid())"
$customRoot = Join-Path $env:ProgramFiles "Korvexor Gateway MSI test $([Guid]::NewGuid())"
$secondaryRoot = Join-Path (Split-Path -Qualifier $repo) ("Korvexor fresh install " + [Guid]::NewGuid())
$secondaryDirectory = Join-Path $secondaryRoot 'missing/parent/Gateway'
$installed = if ($previousPackage) { $customRoot } else { Join-Path (Join-Path $customRoot 'Nested') 'Korvexor Gateway' }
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

function Test-InstalledLinksAndRegistration([string] $directory) {
    $exe = (Resolve-Path -LiteralPath (Join-Path $directory 'korvexor-gateway.exe')).Path
    foreach ($file in @('build-info.json', 'resources/gateway-logo.ico', 'docs/windows-help.txt', 'support/open-logs.cmd')) {
        if (!(Test-Path -LiteralPath (Join-Path $directory $file) -PathType Leaf)) {
            throw "Installed product file is missing: $file"
        }
    }
    $information = Get-Content -Raw -LiteralPath (Join-Path $directory 'build-info.json') | ConvertFrom-Json
    if ((Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant() -ne $information.executableSha256) {
        throw 'Installed executable checksum does not match its build information.'
    }
    $shell = New-Object -ComObject WScript.Shell
    foreach ($path in $links) {
        if (!(Test-Path -LiteralPath $path -PathType Leaf) -or
            $shell.CreateShortcut($path).TargetPath -ne $exe -or
            $shell.CreateShortcut($path).WorkingDirectory.TrimEnd('\') -ne $directory) {
            throw "Missing or invalid installed shortcut: $path"
        }
    }
    $marker = Get-ItemProperty -LiteralPath $markerKey
    $entry = Get-ItemProperty -LiteralPath "HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$($marker.ProductCode)"
    if ($marker.InstallPath.TrimEnd('\') -ne $directory -or $entry.WindowsInstaller -ne 1 -or
        $entry.SystemComponent -eq 1 -or $entry.DisplayName -ne 'Korvexor Gateway' -or
        $entry.InstallLocation.TrimEnd('\') -ne $directory -or (Test-Path -LiteralPath $appsKey)) {
        throw 'The installed product must have one visible native MSI registration.'
    }
    $uninstall = $shell.CreateShortcut($uninstallLink)
    if (!(Test-Path -LiteralPath $uninstallLink -PathType Leaf) -or $uninstall.TargetPath -ne $msiexec -or
        $uninstall.Arguments -ne "/x $($marker.ProductCode) /qf") {
        throw 'The Start menu does not provide the full removal wizard.'
    }
    if (@($legacyTopLevelLinks | Where-Object { Test-Path -LiteralPath $_ }).Count) {
        throw 'Top-level ProgramMenuFolder should not contain legacy Korvexor Gateway shortcuts.'
    }
    return $exe
}

function Test-MsiContainsNoWebView2([string] $msiPath) {
    $installer = New-Object -ComObject WindowsInstaller.Installer
    $database = $null
    try {
        $database = $installer.OpenDatabase($msiPath, 0)
        $checks = @(
            @{ Query = "SELECT ``Name`` FROM ``Binary`` WHERE ``Name`` = 'WebView2Bootstrapper'"; Label = 'Binary WebView2Bootstrapper' }
            @{ Query = "SELECT ``Action`` FROM ``CustomAction`` WHERE ``Action`` = 'InstallWebView2'"; Label = 'CustomAction InstallWebView2' }
            @{ Query = "SELECT ``Action`` FROM ``InstallExecuteSequence`` WHERE ``Action`` = 'InstallWebView2'"; Label = 'InstallExecuteSequence InstallWebView2' }
            @{ Query = "SELECT ``Property`` FROM ``Property`` WHERE ``Property`` = 'WEBVIEW2_MACHINE'"; Label = 'Property WEBVIEW2_MACHINE' }
            @{ Query = "SELECT ``Property`` FROM ``AppSearch`` WHERE ``Property`` = 'WEBVIEW2_MACHINE'"; Label = 'AppSearch WEBVIEW2_MACHINE' }
        )
        foreach ($check in $checks) {
            $view = $database.OpenView($check.Query)
            try {
                $view.Execute()
                $record = $view.Fetch()
                if ($null -ne $record) {
                    [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($record)
                    throw "Built MSI must not contain legacy $($check.Label)."
                }
            } finally {
                try { $view.Close() } catch {}
                [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($view)
            }
        }
    } finally {
        if ($database) {
            [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($database)
        }
        [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($installer)
    }
}

function Test-CredentialInvalidExitCode([string] $executable) {
    $process = Start-Process -FilePath $executable -ArgumentList '--credential', 'invalid' -WindowStyle Hidden -PassThru -Wait
    if ($process.ExitCode -ne 2) {
        throw "Expected --credential invalid to exit with 2, got $($process.ExitCode)."
    }
}

function Test-SandboxLaunch([string] $executable) {
    $sandbox = Join-Path $testRoot 'sandbox/target/release'
    New-Item -ItemType Directory -Path $sandbox -Force | Out-Null
    $copy = Join-Path $sandbox ([IO.Path]::GetFileName($executable))
    Copy-Item -LiteralPath $executable -Destination $copy
    $child = $null
    try {
        $child = Start-Process -FilePath $copy -WorkingDirectory $sandbox -PassThru
        if ($child.WaitForExit(2000)) {
            throw "Sandbox desktop exited prematurely with $($child.ExitCode)."
        }
        Write-Output 'Sandbox desktop started cleanly and remained running.'
    } finally {
        if ($child -and !$child.HasExited -and (!$child.CloseMainWindow() -or !$child.WaitForExit(5000))) {
            Stop-Process -Id $child.Id -ErrorAction SilentlyContinue
            $child.WaitForExit()
        }
    }
}

function Test-NativeWindow([string] $executable) {
    # Use the desktop user's local volume for the sandbox copy.
    # Hosted Windows images can put the checkout and build output on ReFS.
    $local = [Environment]::GetFolderPath('LocalApplicationData')
    $fixture = Join-Path $local "KorvexorGatewayTest-$([Guid]::NewGuid())"
    $copy = Join-Path $fixture ([IO.Path]::GetFileName($executable))
    $child = $null
    New-Item -ItemType Directory -Path $fixture | Out-Null
    try {
        Copy-Item -LiteralPath $executable -Destination $copy
        $child = Start-Process -FilePath $copy -WorkingDirectory $fixture -PassThru
        $deadline = (Get-Date).AddSeconds(45)
        do {
            $child.Refresh()
            if ($child.HasExited) { throw "Sandbox desktop exited with $($child.ExitCode) before opening its window." }
            if ($child.MainWindowHandle -ne [IntPtr]::Zero -and $child.MainWindowTitle -eq 'Korvexor Gateway') {
                if ($child.WaitForExit(2000)) { throw "Sandbox desktop exited with $($child.ExitCode) just after startup." }
                Write-Output 'Sandbox desktop opened its native Windows window.'
                return
            }
            Start-Sleep -Milliseconds 250
        } while ((Get-Date) -lt $deadline)
        throw 'The sandbox desktop did not open its native Windows window within 45 seconds.'
    } finally {
        if ($child -and !$child.HasExited -and (!$child.CloseMainWindow() -or !$child.WaitForExit(5000))) {
            Stop-Process -Id $child.Id
            $child.WaitForExit()
        }
        $resolved = (Resolve-Path -LiteralPath $fixture).Path
        if (!$resolved.StartsWith($local.TrimEnd('\') + '\KorvexorGatewayTest-', [StringComparison]::OrdinalIgnoreCase) -or
            (Get-Item -LiteralPath $resolved -Force).Attributes.HasFlag([IO.FileAttributes]::ReparsePoint)) {
            throw 'Unexpected path for the native window fixture.'
        }
        $cleanupDeadline = (Get-Date).AddSeconds(10)
        do {
            try {
                Remove-Item -LiteralPath $resolved -Recurse -Force
                break
            } catch {
                if ((Get-Date) -ge $cleanupDeadline) { throw }
                Start-Sleep -Milliseconds 250
            }
        } while (Test-Path -LiteralPath $resolved)
    }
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
using System.Collections.Generic;
using System.IO;

static class GatewayDataFixtures
{
    static int Main(string[] args)
    {
        string unified = Path.Combine(args[0], "korvexor");
        string roaming = Path.Combine(args[0], "roaming");
        string local = Path.Combine(args[0], "local");
        string codex = Path.Combine(args[0], "codex");
        string record = Path.Combine(unified, "codex-lifecycle.json");
        string legacyRecord = Path.Combine(roaming, "claude-lifecycle.json");
        string config = Path.Combine(codex, "config.toml");
        string journal = Path.Combine(codex, ".korvexor-desktop.json");
        string policy = Path.Combine(unified, "claude-windows-policy.json");
        string settings = Path.Combine(unified, "settings.json");
        string legacySettings = Path.Combine(roaming, "settings.json");
        string webview = Path.Combine(local, "EBWebView");
        string updates = Path.Combine(unified, "updates");
        string logs = Path.Combine(unified, "logs");
        string downloads = Path.Combine(unified, "downloads");
        string cache = Path.Combine(unified, "cache");
        string unknownFile = Path.Combine(unified, "user-notes.txt");
        Directory.CreateDirectory(unified);
        Directory.CreateDirectory(roaming);
        Directory.CreateDirectory(codex);
        Directory.CreateDirectory(webview);
        Directory.CreateDirectory(Path.Combine(updates, "0.5.0"));
        Directory.CreateDirectory(Path.Combine(logs, "install"));
        Directory.CreateDirectory(Path.Combine(downloads, "claude-1.0.0-abc"));
        Directory.CreateDirectory(cache);
        File.WriteAllText(Path.Combine(webview, "cache"), "Gateway Desktop fixture");
        File.WriteAllText(Path.Combine(updates, "0.5.0", "ready.json"), "{\"version\":\"0.5.0\"}");
        File.WriteAllText(Path.Combine(logs, "install", "install.log"), "ok");
        File.WriteAllText(Path.Combine(downloads, "claude-1.0.0-abc", "download.json"), "{}");
        File.WriteAllText(Path.Combine(cache, "state.bin"), "cached");
        File.WriteAllText(settings, "{\"schema_version\":1,\"launch_on_startup\":true,\"close_to_tray\":true}");
        File.WriteAllText(legacySettings, "{\"schema_version\":1}");
        File.WriteAllText(legacyRecord, "{\"phase\":\"idle\",\"restart\":\"not_required\",\"manual_import_confirmed\":false,\"verification\":null}");
        File.WriteAllText(config, "model = 'unrelated'");

        File.WriteAllText(record, "{\"phase\":\"restore_restart\",\"restart\":\"pending\",\"manual_import_confirmed\":false,\"verification\":null}");
        Check(!GatewayDataActions.CanRemoveFiles(unified, roaming, local, codex, null, null), "pending lifecycle in unified dir");
        File.WriteAllText(record, "{\"phase\":\"idle\",\"restart\":\"completed\",\"manual_import_confirmed\":false,\"verification\":null,\"last_latency_ms\":42}");
        File.WriteAllText(config, "model_provider = 'korvexor'");
        Check(!GatewayDataActions.CanRemoveFiles(unified, roaming, local, codex, null, null), "active Codex integration without a journal");
        File.WriteAllText(config, "model_provider = \"korve\\u0078or\"");
        Check(!GatewayDataActions.CanRemoveFiles(unified, roaming, local, codex, null, null), "escaped active Codex integration");
        File.WriteAllText(config, "model = 'unrelated'");
        File.WriteAllText(journal, "rollback fixture");
        Check(!GatewayDataActions.CanRemoveFiles(unified, roaming, local, codex, null, null), "Codex rollback");
        File.Delete(journal);
        File.WriteAllText(policy, "rollback fixture");
        Check(!GatewayDataActions.CanRemoveFiles(unified, roaming, local, codex, null, null), "Claude rollback record");
        File.Delete(policy);
        File.WriteAllText(unknownFile, "user data");
        Check(!GatewayDataActions.CanRemoveFiles(unified, roaming, local, codex, null, null), "unknown user file in unified dir");
        File.Delete(unknownFile);

        File.WriteAllText(config, "# Previously tried Korvexor\nmodel = 'unrelated'");
        Check(GatewayDataActions.CanRemoveFiles(unified, roaming, local, codex, null, null), "settled unified and legacy local data");
        var targets = new List<string>();
        GatewayDataActions.RemoveGatewayCredentials(targets.Add);
        Check(targets.Count == 14 &&
              targets.Contains("codex.com.korvexor.gateway-desktop") &&
              targets.Contains("claude.com.korvexor.gateway-desktop") &&
              targets.Contains("claude-code.com.korvexor.gateway-desktop") &&
              targets.Contains("cursor.com.korvexor.gateway-desktop") &&
              targets.Contains("opencode.com.korvexor.gateway-desktop") &&
              targets.Contains("codex-transaction-backup.com.korvexor.gateway-desktop") &&
              targets.Contains("claude-transaction-backup.com.korvexor.gateway-desktop") &&
              targets.Contains("claude-code-transaction-backup.com.korvexor.gateway-desktop") &&
              targets.Contains("cursor-transaction-backup.com.korvexor.gateway-desktop") &&
              targets.Contains("opencode-transaction-backup.com.korvexor.gateway-desktop") &&
              targets.Contains("account-access.com.korvexor.gateway-desktop") &&
              targets.Contains("account-refresh.com.korvexor.gateway-desktop") &&
              targets.Contains("account-email.com.korvexor.gateway-desktop") &&
              targets.Contains("account-auth-origin.com.korvexor.gateway-desktop"), "exact credential targets");
        GatewayDataActions.RemoveData(unified, roaming, local, false, false);
        Check(!Directory.Exists(unified) && !Directory.Exists(roaming) && !Directory.Exists(local), "app-owned unified and legacy directories removed");
        Check(File.ReadAllText(config) == "# Previously tried Korvexor\nmodel = 'unrelated'", "Codex config unchanged");

        string programFiles = Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles);
        Check(GatewayInstallDirectory.IsSafe(Path.Combine(programFiles, "Korvexor Gateway")), "Program Files install dir allowed");
        Check(GatewayInstallDirectory.IsSafe(Path.Combine(programFiles, "Korvexor Nested", "Sub", "Korvexor Gateway")), "nested Program Files install dir allowed");
        Check(!GatewayInstallDirectory.IsSafe(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData)), "user-writable LocalAppData rejected");
        Check(!GatewayInstallDirectory.IsSafe(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Korvexor Gateway")), "child of user-writable LocalAppData rejected");
        Check(!GatewayInstallDirectory.IsSafe(Path.Combine(Path.GetPathRoot(programFiles), "Korvexor Gateway")), "bare drive root child rejected");
        return 0;
    }

    private static void Check(bool assertion, string scenario)
    {
        if (!assertion) throw new InvalidOperationException(scenario);
    }
}
'@ | Set-Content -LiteralPath $runnerSource -Encoding utf8
    & $csc /nologo "/out:$runner" "/reference:$dtf" /reference:System.Web.Extensions.dll $runnerSource (Join-Path $repo 'packaging/windows/gateway-data-actions.cs') (Join-Path $repo 'packaging/windows/gateway-install-directory.cs')
    if ($LASTEXITCODE -ne 0) { throw 'Unable to compile isolated cleanup fixture.' }
    & $runner $testRoot
    if ($LASTEXITCODE -ne 0) { throw 'Isolated cleanup fixture failed.' }
}

Push-Location -LiteralPath $repo
try {
    Test-MsiContainsNoWebView2 $package
    Test-CleanupFixtures
    $result = Invoke-TestInstaller '/i' (Join-Path $testRoot 'default-install.log')
    if ($result -ne 0) { throw "Default MSI installation failed with $result. Logs are in $testRoot." }
    $null = Test-InstalledLinksAndRegistration $defaultDirectory
    $result = Invoke-TestInstaller '/x' (Join-Path $testRoot 'default-uninstall.log')
    if ($result -ne 0 -or (Test-Path -LiteralPath $defaultDirectory)) {
        throw "Default MSI uninstall failed with $result. Logs are in $testRoot."
    }
    if ($legacyPackage) {
        $legacyDirectory = Join-Path $testRoot 'legacy-install'
        $result = Invoke-TestInstaller '/i' (Join-Path $testRoot 'legacy-install.log') $legacyDirectory $legacyPackage
        if ($result -ne 0) { throw "Legacy MSI fixture installation failed with $result." }
        try {
            $migrationLog = Join-Path $testRoot 'migration-blocked.log'
            $migrationPackage = if ($sameVersionPackage) { $sameVersionPackage } else { $package }
            $result = Invoke-TestInstaller '/i' $migrationLog $installed $migrationPackage
            if ($result -ne 1603 -or
                !(Select-String -LiteralPath $migrationLog -SimpleMatch 'A previous per-user Korvexor Gateway Desktop is installed' -Quiet) -or
                (Test-Path -LiteralPath $markerKey)) {
                throw 'The machine installer did not require explicit legacy-scope migration.'
            }
        } finally {
            $result = Invoke-TestInstaller '/x' (Join-Path $testRoot 'legacy-uninstall.log') -Installer $legacyPackage
            if ($result -ne 0) { throw "Legacy fixture removal failed with $result." }
        }
    }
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
    $writableProfile = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) "Korvexor MSI unsafe $([Guid]::NewGuid())"
    $unsafeLog = Join-Path $testRoot 'writable-path.log'
    $result = Invoke-TestInstaller '/i' $unsafeLog $writableProfile
    if ($result -ne 1603 -or (Test-Path -LiteralPath $markerKey) -or (Test-Path -LiteralPath $writableProfile)) {
        throw "Expected user-writable profile directory to be rejected with 1603, got $result. Log is in $unsafeLog."
    }
    $result = Invoke-TestInstaller '/i' (Join-Path $testRoot 'new-drive-directory.log') $secondaryDirectory
    if ($result -ne 1603 -or (Test-Path -LiteralPath $markerKey) -or (Test-Path -LiteralPath $secondaryRoot)) {
        throw "Expected non-admin-protected drive-root directory to be rejected with 1603, got $result."
    }
    $junction = Join-Path $env:ProgramFiles "Korvexor MSI junction $([Guid]::NewGuid())"
    $junctionTarget = Join-Path $testRoot 'junction-target'
    New-Item -ItemType Directory -Path $junctionTarget | Out-Null
    New-Item -ItemType Junction -Path $junction -Target $junctionTarget | Out-Null
    try {
        $junctionLog = Join-Path $testRoot 'junction-path.log'
        $result = Invoke-TestInstaller '/i' $junctionLog $junction
        if ($result -ne 1603 -or (Test-Path -LiteralPath $markerKey) -or
            @(Get-ChildItem -LiteralPath $junctionTarget -Force).Count) {
            throw 'The MSI did not reject directory junctions.'
        }
    } finally {
        Remove-Item -LiteralPath $junction -Force
    }

    if ($previousPackage) { $activePackage = $previousPackage }
    $result = Invoke-TestInstaller '/i' (Join-Path $testRoot 'install.log') $installed $activePackage
    if ($result -ne 0) {
        throw "MSI installation failed with $result. Logs are in $testRoot."
    }
    if ($sameVersionPackage) {
        $before = (Get-ItemProperty -LiteralPath $markerKey).ProductCode
        $sameVersionLog = Join-Path $testRoot 'same-version.log'
        $result = Invoke-TestInstaller '/i' $sameVersionLog -Installer $sameVersionPackage
        if ($result -ne 1603 -or (Get-ItemProperty -LiteralPath $markerKey).ProductCode -ne $before -or
            !(Select-String -LiteralPath $sameVersionLog -SimpleMatch 'This machine-wide version of Korvexor Gateway Desktop is already installed' -Quiet)) {
            throw 'A second MSI with the installed machine version was not rejected.'
        }
    }
    if ($previousPackage) {
        $upgradeLog = Join-Path $testRoot 'upgrade.log'
        $result = Invoke-TestInstaller '/i' $upgradeLog $writableProfile
        if ($result -ne 0) { throw "MSI upgrade failed with $result. Log is in $upgradeLog." }
        $activePackage = $package
        if (!(Select-String -LiteralPath $upgradeLog -SimpleMatch 'PROPERTY CHANGE: Adding WIX_UPGRADE_DETECTED property' -Quiet)) {
            throw 'The upgrade did not detect the previous product.'
        }
        if ((Get-ItemProperty -LiteralPath $markerKey).InstallPath.TrimEnd('\') -ne $installed) {
            throw 'The upgrade changed the credential helper installation path.'
        }
    }
    $exe = Test-InstalledLinksAndRegistration $installed
    Test-CredentialInvalidExitCode $exe
    # Run a copy outside the registered installation so Desktop never opens this Windows user's live configuration.
    if ($NativeWindowSmoke) {
        Test-NativeWindow $exe
    } else {
        Test-SandboxLaunch $exe
    }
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
    # MSI removes the application directory. Remove only this run's empty test parents.
    foreach ($directory in (Join-Path $customRoot 'Nested'), $customRoot,
        (Join-Path $secondaryRoot 'missing/parent'), (Join-Path $secondaryRoot 'missing'), $secondaryRoot) {
        if ((Test-Path -LiteralPath $directory -PathType Container) -and
            !(Get-Item -LiteralPath $directory -Force).Attributes.HasFlag([IO.FileAttributes]::ReparsePoint) -and
            !(Get-ChildItem -LiteralPath $directory -Force | Select-Object -First 1)) {
            [IO.Directory]::Delete($directory)
        }
    }
}

if ((Test-Path -LiteralPath (Join-Path $installed 'korvexor-gateway.exe')) -or
    (Test-Path -LiteralPath $startMenuFolder) -or
    @($allLinks | Where-Object { Test-Path -LiteralPath $_ }).Count -or
    (Test-Path -LiteralPath $appsKey) -or
    (Get-ItemProperty -LiteralPath $markerKey -ErrorAction SilentlyContinue).InstallPath) {
    throw 'Uninstall left an application file, shortcut, or registration behind.'
}

Write-Output "MSI rollback, install, machine registration, shortcuts, sandbox launch, quiet uninstall, and isolated data cleanup verified. Logs are in $testRoot."
if ($previousPackage) { Write-Output 'Major upgrade verified.' }
if ($legacyPackage) { Write-Output 'Legacy per-user migration gate verified.' }
if ($sameVersionPackage) { Write-Output 'Duplicate machine MSI version rejected.' }
