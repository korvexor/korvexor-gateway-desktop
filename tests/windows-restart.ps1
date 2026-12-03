param([ValidateSet('success', 'refused', 'unknown')][string]$Scenario)
$ErrorActionPreference = 'Stop'
$env:KORVEXOR_DESKTOP_CLIENT = 'claude'
$env:KORVEXOR_DESKTOP_ACTION = 'restart'
$fixture = [pscustomobject]@{closed=$false; launched=$false; folder=$PSScriptRoot; exe=(Join-Path $PSScriptRoot 'Claude.exe'); scenario=$Scenario}

function Get-AppxPackage {
    [pscustomobject]@{PackageFamilyName='Claude_pzs8sxrjxfjjc'; Version=[version]'5.10.0.0'; PackageFullName='fixture'; InstallLocation=$fixture.folder}
}
function Get-AppxPackageManifest($Package) {
    [pscustomobject]@{Package=[pscustomobject]@{Applications=[pscustomobject]@{
        Application=[pscustomobject]@{Id='Claude'; Executable='Claude.exe'}
    }}}
}
function Get-Process {
    [CmdletBinding()]
    param([string]$Name)
    if ($fixture.launched) {
        [pscustomobject]@{Path=$fixture.exe; Id=401; MainWindowHandle=1; HasExited=$false}
    } elseif (!$fixture.closed) {
        $path = if ($fixture.scenario -eq 'unknown') { $null } else { $fixture.exe }
        $record = [pscustomobject]@{Path=$path; Id=201; MainWindowHandle=1; HasExited=$false; Fixture=$fixture}
        $record | Add-Member ScriptMethod CloseMainWindow {
            if ($this.Fixture.scenario -eq 'refused') { return $false }
            $this.Fixture.closed = $true
            return $true
        }
        $record
    }
}
function Start-Process($FilePath, $ArgumentList, $WindowStyle) {
    if (!$fixture.closed -or $ArgumentList -notlike '*Claude_pzs8sxrjxfjjc!Claude') {
        throw 'Unexpected launch order or target'
    }
    $fixture.launched = $true
}

try {
    & (Join-Path $PSScriptRoot '../src/desktop/windows.ps1')
    if ($Scenario -ne 'success' -or !$fixture.closed -or !$fixture.launched) { throw 'Expected the replacement process' }
} catch {
    if ($Scenario -eq 'success' -or $fixture.launched) { throw }
    $expected = if ($Scenario -eq 'refused') { 'Client refused to quit' } else { 'Cannot determine the path of a running client' }
    if ($_.Exception.Message -ne $expected) { throw }
}
Write-Output "Windows restart fixture passed ($Scenario)"
