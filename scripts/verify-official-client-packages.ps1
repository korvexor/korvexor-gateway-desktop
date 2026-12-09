$ErrorActionPreference = 'Stop'
if (!$env:RUNNER_TEMP) { throw 'Run this read-only verification in the isolated Windows runner.' }
$directory = Join-Path $env:RUNNER_TEMP ('korvexor-client-verification-' + [Guid]::NewGuid())
$null = New-Item -ItemType Directory -Path $directory
$package = Join-Path $directory 'application.msix'
$license = Join-Path $directory 'license.xml'
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
function Download($url, $destination) {
    & curl.exe --fail --silent --show-error --proto '=https' --connect-timeout 20 --max-time 540 --output $destination $url
    if ($LASTEXITCODE -ne 0) { throw 'Official installer download failed.' }
}
try {
    Download 'https://persistent.oaistatic.com/codex-app-prod/ChatGPT-License.xml' $license
    foreach ($product in @('codex','claude')) {
        $source = 'https://persistent.oaistatic.com/codex-app-prod/ChatGPT-x64.msix'
        if ($product -eq 'claude') {
            $source = (& curl.exe --silent --show-error --proto '=https' --max-time 30 --output NUL --write-out '%{redirect_url}' 'https://claude.ai/api/desktop/win32/x64/msix/latest/redirect').Trim()
            if ($LASTEXITCODE -ne 0 -or $source -notmatch '^https://downloads\.claude\.ai/releases/win32/x64/[A-Za-z0-9./_-]+\.msix$') { throw 'Unreviewed Claude source redirect.' }
        }
        Download $source $package
        $archive = [IO.Compression.ZipFile]::OpenRead($package)
        try {
            $entry = $archive.GetEntry('AppxManifest.xml')
            if (!$entry -or $entry.Length -gt 1048576) { throw 'Invalid manifest.' }
            $settings = [Xml.XmlReaderSettings]::new()
            $settings.DtdProcessing = [Xml.DtdProcessing]::Prohibit
            $settings.XmlResolver = $null
            $settings.MaxCharactersInDocument = 1048576
            $stream = $entry.Open()
            $reader = [Xml.XmlReader]::Create($stream, $settings)
            try { $document=[Xml.XmlDocument]::new(); $document.XmlResolver=$null; $document.Load($reader) }
            finally { $reader.Dispose(); $stream.Dispose() }
            $identity=$document.SelectSingleNode('/*[local-name()="Package"]/*[local-name()="Identity"]')
            $version=$identity.GetAttribute('Version')
        } finally { $archive.Dispose() }
        $signature = Get-AuthenticodeSignature -LiteralPath $package
        if ($signature.Status -ne 'Valid' -or !$signature.SignerCertificate) { throw 'Official signature failed Windows validation.' }
        $hash=[Security.Cryptography.SHA256]::Create()
        try { $signer=([BitConverter]::ToString($hash.ComputeHash($signature.SignerCertificate.RawData))).Replace('-','').ToLowerInvariant() }
        finally { $hash.Dispose() }
        $env:KORVEXOR_INSTALLER_FILE=$package
        $env:KORVEXOR_INSTALLER_PRODUCT=$product
        $env:KORVEXOR_INSTALLER_ARCH='x64'
        $env:KORVEXOR_INSTALLER_VERSION=$version
        $env:KORVEXOR_INSTALLER_SIGNER=$signer
        & (Join-Path $PSScriptRoot '../src/installers/verify-windows-package.ps1')
        $proof=[ordered]@{schema=1;sourceSha=$env:GITHUB_SHA;product=$product;platform='windows';arch='x64';version=$version;
            sourceUrl=$source;sha256=(Get-FileHash -LiteralPath $package -Algorithm SHA256).Hash.ToLowerInvariant();sizeBytes=(Get-Item -LiteralPath $package).Length;signer=$signer}
        if($product -eq 'codex'){$proof.licenseSha256=(Get-FileHash -LiteralPath $license -Algorithm SHA256).Hash.ToLowerInvariant()}
        Write-Output ('CLIENT_ASSET_PROOF ' + ($proof | ConvertTo-Json -Compress))
        Remove-Item -LiteralPath $package
    }
} finally {
    # Only fixed files in this invocation's new directory are removed, never recursively.
    $root=[IO.Path]::GetFullPath($env:RUNNER_TEMP).TrimEnd('\') + '\'
    if (![IO.Path]::GetFullPath($directory).StartsWith($root,[StringComparison]::OrdinalIgnoreCase)) { throw 'Unexpected verifier directory.' }
    foreach($file in @($package,$license)){if(Test-Path -LiteralPath $file){Remove-Item -LiteralPath $file}}
    Remove-Item -LiteralPath $directory
}
