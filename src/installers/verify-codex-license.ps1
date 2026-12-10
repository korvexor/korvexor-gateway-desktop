$ErrorActionPreference = 'Stop'
$licensePath = $env:KORVEXOR_INSTALLER_LICENSE
$license = Get-Item -LiteralPath $licensePath
if ($license.Length -lt 1 -or $license.Length -gt 1048576) { throw 'LICENSE_INVALID' }
$settings = [Xml.XmlReaderSettings]::new()
$settings.DtdProcessing = [Xml.DtdProcessing]::Prohibit
$settings.XmlResolver = $null
$settings.MaxCharactersInDocument = 1048576
$reader = [Xml.XmlReader]::Create($licensePath, $settings)
try {
    $licenseDocument = [Xml.XmlDocument]::new()
    $licenseDocument.PreserveWhitespace = $true
    $licenseDocument.XmlResolver = $null
    $licenseDocument.Load($reader)
} finally { $reader.Dispose() }
$ns = [Xml.XmlNamespaceManager]::new($licenseDocument.NameTable)
$ns.AddNamespace('l', 'urn:schemas-microsoft-com:windows:store:licensing:ls')
$ns.AddNamespace('s', 'http://www.w3.org/2000/09/xmldsig#')
$root = $licenseDocument.SelectSingleNode('/l:License', $ns)
if (!$root -or $root.GetAttribute('Version') -ne '3' -or
    $root.SelectSingleNode('l:Binding/l:ProductID', $ns).InnerText -ne '9PLM9XGG6VKS' -or
    $root.SelectSingleNode('l:Binding/l:PFM', $ns).InnerText -ine 'openai.codex_2p2nqsd0c76g0' -or
    [Convert]::FromBase64String($root.SelectSingleNode('l:SPLicenseBlock', $ns).InnerText).Length -lt 128) { throw 'LICENSE_BINDING_INVALID' }
Add-Type -AssemblyName System.Security
$signatures = $root.SelectNodes('s:Signature', $ns)
if ($signatures.Count -ne 1) { throw 'LICENSE_SIGNATURE_INVALID' }
$licenseSignature = $signatures[0]
if ($licenseSignature.SelectNodes('s:KeyInfo/*', $ns).Count -ne 1 -or
    $licenseSignature.SelectNodes('s:KeyInfo/s:KeyValue/*', $ns).Count -ne 1 -or
    $licenseSignature.SelectNodes('s:KeyInfo/s:KeyValue/s:RSAKeyValue', $ns).Count -ne 1) { throw 'LICENSE_KEYINFO_INVALID' }
$modulus = [Convert]::FromBase64String($licenseSignature.SelectSingleNode('s:KeyInfo/s:KeyValue/s:RSAKeyValue/s:Modulus', $ns).InnerText)
$exponent = [Convert]::FromBase64String($licenseSignature.SelectSingleNode('s:KeyInfo/s:KeyValue/s:RSAKeyValue/s:Exponent', $ns).InnerText)
$hash = [Security.Cryptography.SHA256]::Create()
try { $keyDigest = ([BitConverter]::ToString($hash.ComputeHash(($modulus + $exponent)))).Replace('-', '').ToLowerInvariant() }
finally { $hash.Dispose() }
# Pin the Microsoft Store signing key from the reviewed official offline license.
if ($keyDigest -ne '5a11a9c93fddd4272bcf31751eed1d06ad8adf1e5e87b074e98964cc7b8c3c6e') { throw 'LICENSE_SIGNER_INVALID' }
$signed = [Security.Cryptography.Xml.SignedXml]::new($licenseDocument)
$signed.LoadXml($licenseSignature)
$parameters = [Security.Cryptography.RSAParameters]::new()
$parameters.Modulus = $modulus
$parameters.Exponent = $exponent
$rsa = [Security.Cryptography.RSA]::Create()
try {
    $rsa.ImportParameters($parameters)
    if ($signed.SignedInfo.References.Count -ne 1 -or $signed.SignedInfo.References[0].Uri -ne '' -or !$signed.CheckSignature($rsa)) { throw 'LICENSE_SIGNATURE_INVALID' }
} finally { $rsa.Dispose() }
