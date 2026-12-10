param(
    [Parameter(Mandatory)][ValidateSet('codex','claude')][string] $Product,
    [Parameter(Mandatory)][string] $Package,
    [string] $License,
    [Parameter(Mandatory)][uri] $SourceUrl,
    [string] $OutputDirectory = (Join-Path (Split-Path -Parent $PSScriptRoot) 'target/client-download-assets')
)
$ErrorActionPreference = 'Stop'
$allowed = if ($Product -eq 'codex') { @('persistent.oaistatic.com') } else { @('downloads.claude.ai','claude.ai') }
if ($SourceUrl.Scheme -ne 'https' -or $SourceUrl.Host -notin $allowed -or $SourceUrl.Port -ne 443 -or $SourceUrl.UserInfo -or $SourceUrl.Fragment) { throw 'Only reviewed official HTTPS sources are allowed.' }
$packageFile = Get-Item -LiteralPath $Package
if ($packageFile.PSIsContainer -or $packageFile.Extension -ne '.msix' -or $packageFile.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Expected a regular official MSIX.' }
if ($Product -eq 'codex' -and !$License) { throw 'Codex requires the matching official offline license.' }
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
$archive = [IO.Compression.ZipFile]::OpenRead($packageFile.FullName)
try {
    $entry = $archive.GetEntry('AppxManifest.xml')
    if (!$entry -or $entry.Length -gt 1048576) { throw 'Invalid package manifest.' }
    $settings = [Xml.XmlReaderSettings]::new()
    $settings.DtdProcessing = [Xml.DtdProcessing]::Prohibit
    $settings.XmlResolver = $null
    $settings.MaxCharactersInDocument = 1048576
    $stream = $entry.Open()
    $reader = [Xml.XmlReader]::Create($stream, $settings)
    try { $document = [Xml.XmlDocument]::new(); $document.XmlResolver=$null; $document.Load($reader) }
    finally { $reader.Dispose(); $stream.Dispose() }
    $identity = $document.SelectSingleNode('/*[local-name()="Package"]/*[local-name()="Identity"]')
    $version = $identity.GetAttribute('Version')
    $arch = $identity.GetAttribute('ProcessorArchitecture')
} finally { $archive.Dispose() }
if ($version -notmatch '^\d+\.\d+\.\d+\.\d+$' -or $arch -notin @('x64','arm64')) { throw 'Unsupported native version or architecture.' }
$signature = Get-AuthenticodeSignature -LiteralPath $packageFile.FullName
if ($signature.Status -ne 'Valid' -or !$signature.SignerCertificate) { throw 'The official package signature must validate on Windows.' }
$hash = [Security.Cryptography.SHA256]::Create()
try { $signer = ([BitConverter]::ToString($hash.ComputeHash($signature.SignerCertificate.RawData))).Replace('-','').ToLowerInvariant() }
finally { $hash.Dispose() }
$null = New-Item -ItemType Directory -Force -Path $OutputDirectory
$staging = Join-Path (Resolve-Path -LiteralPath $OutputDirectory).Path ([Guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $staging
$stagedPackage = Join-Path $staging 'application.msix'
Copy-Item -LiteralPath $packageFile.FullName -Destination $stagedPackage
if ($Product -eq 'codex') { Copy-Item -LiteralPath (Resolve-Path -LiteralPath $License).Path -Destination (Join-Path $staging 'license.xml') }
$env:KORVEXOR_INSTALLER_FILE = $stagedPackage
$env:KORVEXOR_INSTALLER_PRODUCT = $Product
$env:KORVEXOR_INSTALLER_ARCH = $arch
$env:KORVEXOR_INSTALLER_VERSION = $version
$env:KORVEXOR_INSTALLER_SIGNER = $signer
& (Join-Path $PSScriptRoot '../src/installers/verify-windows-package.ps1')
$kind = if ($Product -eq 'codex') { 'zip' } else { 'msix' }
$asset = $stagedPackage
if ($kind -eq 'zip') {
    $asset = Join-Path $staging 'codex-offline.zip'
    & python (Join-Path $PSScriptRoot 'create-codex-bundle.py') $staging $asset
    if ($LASTEXITCODE -ne 0) { throw 'The uncompressed offline bundle could not be created.' }
}
$digest = (Get-FileHash -LiteralPath $asset -Algorithm SHA256).Hash.ToLowerInvariant()
$published = Join-Path $staging ($digest + '.installer')
Copy-Item -LiteralPath $asset -Destination $published
$metadata = [ordered]@{product=$Product;platform='windows';arch=$arch;sourceUrl=$SourceUrl.AbsoluteUri;
    version=$version;filename="$Product-$version-$arch.$kind";sha256=$digest;sizeBytes=(Get-Item -LiteralPath $published).Length;installerType=$kind;signer=$signer}
if ($Product -eq 'codex') { $metadata.bundleId='OpenAI.Codex_2p2nqsd0c76g0' }
$origins = @{}; $origins[$Product]=@($SourceUrl.GetLeftPart([UriPartial]::Authority))
$catalog = @{origins=$origins;assets=@($metadata)} | ConvertTo-Json -Depth 5
[IO.File]::WriteAllText((Join-Path $staging 'catalog-fragment.json'), $catalog, [Text.UTF8Encoding]::new($false))
Write-Output "Prepared $Product $version $arch for Ops review. Artifact SHA256=$digest"
Write-Output "Output=$staging"
