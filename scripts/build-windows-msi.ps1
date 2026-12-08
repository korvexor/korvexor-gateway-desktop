param(
    [string] $WixDirectory = (Join-Path $env:LOCALAPPDATA 'tauri/WixTools314')
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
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
    New-Item -ItemType Directory -Force -Path $output | Out-Null

    $bootstrapper = Join-Path $output 'MicrosoftEdgeWebview2Setup.exe'
    if (!(Test-Path -LiteralPath $bootstrapper)) {
        Invoke-WebRequest -Uri 'https://go.microsoft.com/fwlink/p/?LinkId=2124703' -OutFile $bootstrapper -TimeoutSec 75
    }
    $signature = Get-AuthenticodeSignature -LiteralPath $bootstrapper
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '(^|,\s*)O=Microsoft Corporation(,|$)') {
        throw 'The WebView2 bootstrapper does not have a valid Microsoft signature.'
    }

    $version = (Get-Content -Raw -LiteralPath 'tauri.conf.json' | ConvertFrom-Json).version
    $windowsSources = Join-Path $repo 'packaging/windows'
    $source = Join-Path $windowsSources 'gateway-desktop.wxs'
    $ui = Join-Path $windowsSources 'gateway-desktop-ui.wxs'
    $object = Join-Path $output 'gateway-desktop.wixobj'
    $uiObject = Join-Path $output 'gateway-desktop-ui.wixobj'
    $package = Join-Path $output "korvexor-gateway-desktop-$version-windows-x64.msi"
    $icon = Join-Path $repo 'icons/gateway-logo.ico'
    $actionsAssembly = Join-Path $output 'GatewayDataActions.dll'
    $actions = Join-Path $output 'GatewayDataActions.CA.dll'
    & $csc /nologo /target:library /optimize+ "/out:$actionsAssembly" "/reference:$dtf" /reference:System.Web.Extensions.dll (Join-Path $windowsSources 'gateway-data-actions.cs') (Join-Path $windowsSources 'gateway-install-directory.cs')
    if ($LASTEXITCODE -ne 0) { throw 'Gateway Desktop MSI custom action compilation failed.' }
    & $makeSfx $actions $sfx $actionsAssembly $dtf (Join-Path $windowsSources 'CustomAction.config')
    if ($LASTEXITCODE -ne 0) { throw 'Gateway Desktop MSI custom action packaging failed.' }
    & (Join-Path $wix 'candle.exe') -nologo -arch x64 "-dProductVersion=$version" "-dApplicationExe=$application" "-dWebView2Bootstrapper=$bootstrapper" "-dIconFile=$icon" "-dGatewayDataActions=$actions" -out $object $source
    if ($LASTEXITCODE -ne 0) { throw 'WiX compilation failed.' }
    & (Join-Path $wix 'candle.exe') -nologo -arch x64 -out $uiObject $ui
    if ($LASTEXITCODE -ne 0) { throw 'WiX wizard compilation failed.' }
    # ICE57 treats the standard shell folders as per-user. The package requires ALLUSERS=1,
    # which sends both those folders and the HKMU shortcut key path to their machine locations.
    & (Join-Path $wix 'light.exe') -nologo -sice:ICE57 -ext (Join-Path $wix 'WixUIExtension.dll') -loc (Join-Path $windowsSources 'gateway-desktop-en-us.wxl') -cultures:en-us -out $package $object $uiObject
    if ($LASTEXITCODE -ne 0) { throw 'WiX packaging failed.' }

    $digest = (Get-FileHash -Algorithm SHA256 -LiteralPath $package).Hash.ToLowerInvariant()
    Set-Content -LiteralPath ($package + '.sha256') -Value "$digest  $([IO.Path]::GetFileName($package))" -Encoding ascii
    Get-Item -LiteralPath $package
} finally {
    Pop-Location
}
