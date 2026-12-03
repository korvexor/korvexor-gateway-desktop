param(
    [string] $WixDirectory = (Join-Path $env:LOCALAPPDATA 'tauri/WixTools314')
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$wix = (Resolve-Path -LiteralPath $WixDirectory).Path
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
    $source = Join-Path $repo 'packaging/windows/gateway-desktop.wxs'
    $object = Join-Path $output 'gateway-desktop.wixobj'
    $package = Join-Path $output "korvexor-gateway-desktop-$version-windows-x64.msi"
    $icon = Join-Path $repo 'icons/gateway-logo.ico'
    & (Join-Path $wix 'candle.exe') -nologo -arch x64 "-dProductVersion=$version" "-dApplicationExe=$application" "-dWebView2Bootstrapper=$bootstrapper" "-dIconFile=$icon" -out $object $source
    if ($LASTEXITCODE -ne 0) { throw 'WiX compilation failed.' }
    & (Join-Path $wix 'light.exe') -nologo -out $package $object
    if ($LASTEXITCODE -ne 0) { throw 'WiX packaging failed.' }

    $digest = (Get-FileHash -Algorithm SHA256 -LiteralPath $package).Hash.ToLowerInvariant()
    Set-Content -LiteralPath ($package + '.sha256') -Value "$digest  $([IO.Path]::GetFileName($package))" -Encoding ascii
    Get-Item -LiteralPath $package
} finally {
    Pop-Location
}
