param([string] $OfficialLicense)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$fixture = Join-Path $repo ('target/client-package-tests/' + [Guid]::NewGuid())
$null = New-Item -ItemType Directory -Path $fixture
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
$env:KORVEXOR_INSTALLER_FILE = Join-Path $fixture 'application.msix'
$env:KORVEXOR_INSTALLER_PRODUCT = 'claude'
$env:KORVEXOR_INSTALLER_ARCH = 'x64'
$env:KORVEXOR_INSTALLER_VERSION = '1.2.3.4'
$certificate = [byte[]](1, 2, 3)
$hash = [Security.Cryptography.SHA256]::Create()
try { $env:KORVEXOR_INSTALLER_SIGNER = ([BitConverter]::ToString($hash.ComputeHash($certificate))).Replace('-', '') }
finally { $hash.Dispose() }
function Get-AuthenticodeSignature { param($LiteralPath) [pscustomobject]@{Status='Valid'; SignerCertificate=[pscustomobject]@{RawData=$certificate}} }
function Write-Fixture($name, $version = '1.2.3.4', $architecture = 'x64', $publisher = '') {
    if (!$publisher) { $publisher = if ($name -eq 'OpenAI.Codex') { 'CN=50BDFD77-8903-4850-9FFE-6E8522F64D5B' } else { 'CN="Anthropic, PBC", O="Anthropic, PBC", L=San Francisco, S=California, C=US, SERIALNUMBER=4860621, OID.2.5.4.15=Private Organization, OID.1.3.6.1.4.1.311.60.2.1.2=Delaware, OID.1.3.6.1.4.1.311.60.2.1.3=US' } }
    if (Test-Path -LiteralPath $env:KORVEXOR_INSTALLER_FILE) { Remove-Item -LiteralPath $env:KORVEXOR_INSTALLER_FILE }
    $archive = [IO.Compression.ZipFile]::Open($env:KORVEXOR_INSTALLER_FILE, [IO.Compression.ZipArchiveMode]::Create)
    try {
        $entry = $archive.CreateEntry('AppxManifest.xml')
        $writer = [IO.StreamWriter]::new($entry.Open())
        try { $writer.Write('<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"><Identity Name="'+$name+'" Publisher="'+[Security.SecurityElement]::Escape($publisher)+'" Version="'+$version+'" ProcessorArchitecture="'+$architecture+'" /></Package>') }
        finally { $writer.Dispose() }
    } finally { $archive.Dispose() }
}
$verify = [scriptblock]::Create([IO.File]::ReadAllText((Join-Path $repo 'src/installers/verify-windows-package.ps1')))
function Expect-Failure($message) {
    $rejected = $false
    try { & $verify } catch { $rejected = $true }
    if (!$rejected) { throw $message }
}
Write-Fixture 'Claude'
& $verify
Write-Fixture 'AnotherApp'
Expect-Failure 'Wrong application identity was accepted'
Write-Fixture 'Claude' '1.2.3.4' 'x64' 'CN=Different Publisher'
Expect-Failure 'Wrong package publisher was accepted'
Write-Fixture 'Claude' '1.2.3.5'
Expect-Failure 'Wrong version was accepted'
Write-Fixture 'Claude' '1.2.3.4' 'arm64'
Expect-Failure 'Wrong architecture was accepted'
$env:KORVEXOR_INSTALLER_PRODUCT = 'codex'
Write-Fixture 'OpenAI.Codex'
Expect-Failure 'Missing offline license was accepted'
[IO.File]::WriteAllText((Join-Path $fixture 'license.xml'), '<License>fixture</License>')
Expect-Failure 'An empty unsigned offline license was accepted'
if ($OfficialLicense) {
    Copy-Item -LiteralPath (Resolve-Path -LiteralPath $OfficialLicense).Path -Destination (Join-Path $fixture 'license.xml') -Force
    & $verify
    $licenseXml = [IO.File]::ReadAllText((Join-Path $fixture 'license.xml'))
    [IO.File]::WriteAllText((Join-Path $fixture 'license.xml'), $licenseXml.Replace('openai.codex_2p2nqsd0c76g0', 'another.app_2p2nqsd0c76g0'))
    Expect-Failure 'Wrong product offline license was accepted'
    [IO.File]::WriteAllText((Join-Path $fixture 'license.xml'), $licenseXml.Replace('2026-07-09', '2026-07-10'))
    Expect-Failure 'Tampered signed offline license was accepted'
}
[IO.File]::WriteAllText((Join-Path $fixture 'license.xml'), '<!DOCTYPE License [<!ENTITY x SYSTEM "file:///missing">]><License>&x;</License>')
Expect-Failure 'External entity in license was accepted'
Write-Output 'Read-only package verifier fixtures passed: identity, version, architecture, license and XML entity restrictions. No client installed or launched.'
