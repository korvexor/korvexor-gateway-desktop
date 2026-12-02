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
    $package.PackageFamilyName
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
$running = @(Get-Process -Name $processName -ErrorAction SilentlyContinue |
    Where-Object { $_.Path -eq $executable })
foreach ($process in $running | Where-Object MainWindowHandle -ne 0) {
    if (!$process.CloseMainWindow()) { throw 'Client refused to quit' }
}
foreach ($process in $running) {
    if (!$process.WaitForExit(8000)) { throw 'Client is still running' }
}
$explorer = Join-Path $env:SystemRoot 'explorer.exe'
Start-Process -FilePath $explorer -ArgumentList "shell:AppsFolder\$($package.PackageFamilyName)!$appId" -WindowStyle Hidden
