param(
    [string] $WixDirectory = (Join-Path $env:LOCALAPPDATA 'tauri/WixTools314'),
    [switch] $LocalBuild
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$buildLogs = Join-Path $repo 'target/build-logs'
New-Item -ItemType Directory -Force -Path $buildLogs | Out-Null
$buildLog = Join-Path $buildLogs ('windows-msi-' + (Get-Date -Format 'yyyyMMdd-HHmmss') + '.log')
Start-Transcript -LiteralPath $buildLog | Out-Null
try {
$wix = (Resolve-Path -LiteralPath $WixDirectory).Path
$sdk = Join-Path $wix 'sdk'
if (!(Test-Path -LiteralPath $sdk -PathType Container)) {
    $sdk = Join-Path (Split-Path -Parent $wix) 'sdk'
}
$csc = Join-Path $env:SystemRoot 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
$dtf = Join-Path $sdk 'Microsoft.Deployment.WindowsInstaller.dll'
$makeSfx = Join-Path $sdk 'MakeSfxCA.exe'
$sfx = Join-Path $sdk 'x64/sfxca.dll'
foreach ($tool in @($csc, $dtf, $makeSfx, $sfx)) {
    if (!(Test-Path -LiteralPath $tool -PathType Leaf)) {
        throw 'The full WiX 3.14 SDK and .NET Framework 4.x compiler are required to build the uninstall action.'
    }
}
Push-Location -LiteralPath $repo
try {
    $rustHost = rustc -vV | Where-Object { $_ -like 'host: *' }
    if ($rustHost -ne 'host: x86_64-pc-windows-msvc') {
        throw 'This packaging command requires the Windows x64 MSVC Rust toolchain.'
    }

    cargo build --locked --release --features live
    if ($LASTEXITCODE -ne 0) { throw 'Rust release build failed.' }

    $metadata = cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'Unable to read Cargo output paths.' }
    $targetDirectory = $metadata.target_directory
    $application = Join-Path $targetDirectory 'release/korvexor-gateway-desktop.exe'
    $output = Join-Path $targetDirectory 'windows-msi'
    if ($LocalBuild) { $output = Join-Path $output 'local' }
    New-Item -ItemType Directory -Force -Path $output | Out-Null

    $bootstrapper = Join-Path $output 'MicrosoftEdgeWebview2Setup.exe'
    if (!(Test-Path -LiteralPath $bootstrapper)) {
        $existingBootstrapper = Join-Path $targetDirectory 'windows-msi/MicrosoftEdgeWebview2Setup.exe'
        if ($LocalBuild -and (Test-Path -LiteralPath $existingBootstrapper -PathType Leaf)) {
            Copy-Item -LiteralPath $existingBootstrapper -Destination $bootstrapper
        } else {
            Invoke-WebRequest -Uri 'https://go.microsoft.com/fwlink/p/?LinkId=2124703' -OutFile $bootstrapper -TimeoutSec 75
        }
    }
    $signature = Get-AuthenticodeSignature -LiteralPath $bootstrapper
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '(^|,\s*)O=Microsoft Corporation(,|$)') {
        throw 'The WebView2 bootstrapper does not have a valid Microsoft signature.'
    }

    $version = (Get-Content -Raw -LiteralPath 'tauri.conf.json' | ConvertFrom-Json).version
    $windowsSources = Join-Path $repo 'packaging/windows'
    $infoFile = Join-Path $output 'build-info.json'
    $revision = git rev-parse HEAD
    if ($LASTEXITCODE) { throw 'Unable to identify build source.' }
    $dirty = [bool](git status --porcelain)
    $information = [ordered]@{
        product = 'Korvexor Gateway Desktop'; version = $version
        sourceRevision = $revision; sourceModified = $dirty; localBuild = [bool]$LocalBuild
        builtAt = [DateTime]::UtcNow.ToString('o')
        executableSha256 = (Get-FileHash -LiteralPath $application -Algorithm SHA256).Hash.ToLowerInvariant()
    }
    [IO.File]::WriteAllText($infoFile, ($information | ConvertTo-Json), [Text.UTF8Encoding]::new($false))
    $allowSameVersion = if ($LocalBuild) { 'yes' } else { 'no' }
    $source = Join-Path $windowsSources 'gateway-desktop.wxs'
    $ui = Join-Path $windowsSources 'gateway-desktop-ui.wxs'
    $object = Join-Path $output 'gateway-desktop.wixobj'
    $uiObject = Join-Path $output 'gateway-desktop-ui.wixobj'
    $package = Join-Path $output "korvexor-gateway-desktop-$version-windows-x64.msi"
    $icon = Join-Path $repo 'icons/gateway-logo.ico'
    $actionsAssembly = Join-Path $output 'GatewayDataActions.dll'
    $actions = Join-Path $output 'GatewayDataActions.CA.dll'
    & $csc /nologo /target:library /optimize+ "/out:$actionsAssembly" "/reference:$dtf" /reference:System.Web.Extensions.dll (Join-Path $windowsSources 'gateway-data-actions.cs') (Join-Path $windowsSources 'gateway-install-directory.cs') (Join-Path $windowsSources 'gateway-install-diagnostics.cs')
    if ($LASTEXITCODE -ne 0) { throw 'Gateway Desktop MSI custom action compilation failed.' }
    & $makeSfx $actions $sfx $actionsAssembly $dtf (Join-Path $windowsSources 'CustomAction.config')
    if ($LASTEXITCODE -ne 0) { throw 'Gateway Desktop MSI custom action packaging failed.' }
    & (Join-Path $wix 'candle.exe') -nologo -arch x64 "-dProductVersion=$version" "-dApplicationExe=$application" "-dWebView2Bootstrapper=$bootstrapper" "-dIconFile=$icon" "-dGatewayDataActions=$actions" "-dBuildInformation=$infoFile" "-dWindowsSources=$windowsSources" "-dAllowSameVersionUpgrades=$allowSameVersion" -out $object $source
    if ($LASTEXITCODE -ne 0) { throw 'WiX compilation failed.' }
    & (Join-Path $wix 'candle.exe') -nologo -arch x64 -out $uiObject $ui
    if ($LASTEXITCODE -ne 0) { throw 'WiX wizard compilation failed.' }
    # ICE57 treats the standard shell folders as per-user. The package requires ALLUSERS=1,
    # which sends both those folders and the HKMU shortcut key path to their machine locations.
    & (Join-Path $wix 'light.exe') -nologo -sice:ICE57 -ext (Join-Path $wix 'WixUIExtension.dll') -loc (Join-Path $windowsSources 'gateway-desktop-en-us.wxl') -cultures:en-us -out $package $object $uiObject
    if ($LASTEXITCODE -ne 0) { throw 'WiX packaging failed.' }

    $digest = (Get-FileHash -Algorithm SHA256 -LiteralPath $package).Hash.ToLowerInvariant()
    Set-Content -LiteralPath ($package + '.sha256') -Value "$digest  $([IO.Path]::GetFileName($package))" -Encoding ascii
    Copy-Item -LiteralPath (Join-Path $windowsSources 'install-local.ps1') -Destination (Join-Path $output 'Install.ps1') -Force
    $launcher = '@echo off' + "`r`n" + 'powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0Install.ps1" -Msi "' + [IO.Path]::GetFileName($package) + '"' + "`r`n"
    [IO.File]::WriteAllText((Join-Path $output 'Install.cmd'), $launcher, [Text.Encoding]::ASCII)
    Copy-Item -LiteralPath (Join-Path $windowsSources 'windows-help.txt') -Destination (Join-Path $output 'windows-help.txt') -Force
    if ($LocalBuild) {
        $delivery = Join-Path $repo "releases/windows/$version"
        New-Item -ItemType Directory -Path $delivery -Force | Out-Null
        foreach ($file in @([IO.Path]::GetFileName($package), ([IO.Path]::GetFileName($package) + '.sha256'),
            'Install.cmd', 'Install.ps1', 'build-info.json', 'windows-help.txt')) {
            Copy-Item -LiteralPath (Join-Path $output $file) -Destination (Join-Path $delivery $file) -Force
        }
        Get-Item -LiteralPath (Join-Path $delivery ([IO.Path]::GetFileName($package)))
    } else {
        Get-Item -LiteralPath $package
    }
} finally {
    Pop-Location
}
} finally {
    Stop-Transcript | Out-Null
    Write-Output "Build log: $buildLog"
}
