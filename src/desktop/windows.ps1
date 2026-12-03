$ErrorActionPreference = 'Stop'
switch ($env:KORVEXOR_DESKTOP_CLIENT) {
    'codex' {
        $knownPackages = @('OpenAI.Codex_2p2nqsd0c76g0', 'OpenAI.ChatGPT-Desktop_2p2nqsd0c76g0')
    }
    'claude' {
        $knownPackages = @('Claude_pzs8sxrjxfjjc')
    }
    default { throw 'Unknown client' }
}

$package = Get-AppxPackage | Where-Object { $_.PackageFamilyName -in $knownPackages } |
    Sort-Object { [array]::IndexOf($knownPackages, $_.PackageFamilyName) } | Select-Object -First 1
if (!$package) { throw 'Official package not installed' }
if ($env:KORVEXOR_DESKTOP_CLIENT -eq 'claude' -and $package.Version -lt [version]'4.16336.0.0') {
    throw 'This Claude Desktop package needs an update'
}
if ($env:KORVEXOR_DESKTOP_ACTION -eq 'detect') {
    $package.Version.ToString()
    exit 0
}
if ($env:KORVEXOR_DESKTOP_ACTION -ne 'restart') { throw 'Unknown action' }

$manifest = Get-AppxPackageManifest -Package $package.PackageFullName
$appId = if ($env:KORVEXOR_DESKTOP_CLIENT -eq 'claude') { 'Claude' } else { 'App' }
$application = $manifest.Package.Applications.Application |
    Where-Object { $_.Id -eq $appId -and $_.Executable } | Select-Object -First 1
if (!$application -or !$package.InstallLocation) { throw 'Official executable unavailable' }
$executable = [IO.Path]::GetFullPath((Join-Path $package.InstallLocation $application.Executable))
$processName = [IO.Path]::GetFileNameWithoutExtension($executable)
function Get-TargetProcess {
    foreach ($candidate in @(Get-Process -Name $processName -ErrorAction SilentlyContinue)) {
        if ($candidate.HasExited) { continue }
        if (!$candidate.Path) { throw 'Cannot determine the path of a running client' }
        if ($candidate.Path -eq $executable) { $candidate }
    }
}
$running = @(Get-TargetProcess)
$previousIds = @($running | Select-Object -ExpandProperty Id)
$quitDeadline = [DateTime]::UtcNow.AddSeconds(12)
foreach ($process in $running | Where-Object MainWindowHandle -ne 0) {
    if (!$process.CloseMainWindow() -and !$process.HasExited) { throw 'Client refused to quit' }
}
while (@(Get-TargetProcess).Count -gt 0) {
    if ([DateTime]::UtcNow -ge $quitDeadline) { throw 'Client is still running' }
    Start-Sleep -Milliseconds 250
}
$explorer = Join-Path $env:SystemRoot 'explorer.exe'
Start-Process -FilePath $explorer -ArgumentList "shell:AppsFolder\$($package.PackageFamilyName)!$appId" -WindowStyle Hidden
$launchDeadline = [DateTime]::UtcNow.AddSeconds(22)
do {
    $launched = @(Get-TargetProcess | Where-Object { $_.Id -notin $previousIds -and $_.MainWindowHandle -ne 0 })
    if ($launched.Count -gt 0) { exit 0 }
    Start-Sleep -Milliseconds 250
} while ([DateTime]::UtcNow -lt $launchDeadline)
throw 'New client window not detected'
