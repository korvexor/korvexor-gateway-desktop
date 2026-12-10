param([ValidateSet('success', 'refused', 'unknown', 'tray', 'codex-shortcut', 'codex-blocked')][string]$Scenario)
$ErrorActionPreference = 'Stop'
$env:KORVEXOR_DESKTOP_CLIENT = 'claude'
$env:KORVEXOR_DESKTOP_ACTION = 'restart'
$scriptPath = Join-Path $PSScriptRoot '../src/desktop/windows.ps1'
$restart = [scriptblock]::Create([IO.File]::ReadAllText($scriptPath))

if ($Scenario -in @('tray', 'codex-shortcut', 'codex-blocked')) {
    $shortcut = $Scenario -in @('codex-shortcut', 'codex-blocked')
    if ($shortcut) { $env:KORVEXOR_DESKTOP_CLIENT = 'codex' }
    $testName = 'KorvexorRestartFixture' + [guid]::NewGuid().ToString('N')
    $testFolder = Join-Path ([IO.Path]::GetTempPath()) $testName
    $null = [IO.Directory]::CreateDirectory($testFolder)
    $testExecutable = Join-Path $testFolder "$testName.exe"
    $testConfig = "$testExecutable.config"
    $started = [pscustomobject]@{original=$null; replacement=$null}
    try {
        [IO.File]::WriteAllText($testConfig, @'
<configuration>
  <runtime>
    <AppContextSwitchOverrides value="Switch.UseLegacyAccessibilityFeatures=false;Switch.UseLegacyAccessibilityFeatures.2=false;Switch.UseLegacyAccessibilityFeatures.3=false;Switch.UseLegacyAccessibilityFeatures.4=false;Switch.UseLegacyAccessibilityFeatures.5=false" />
  </runtime>
</configuration>
'@)
        $fixtureSource = @'
using System;
using System.Windows.Forms;

public static class RestartFixture {
    [STAThread]
    public static void Main() {
        using (var app = new ShortcutForm { Text = "Korvexor restart test fixture" }) {
            var menu = new MenuStrip();
            var file = new ToolStripMenuItem("File");
            var exit = new ToolStripMenuItem("Exit");
            menu.Items.Add(file);
            file.DropDownItems.Add(exit);
            if (!ShortcutForm.ShortcutOnly) app.Controls.Add(menu);
            app.MainMenuStrip = menu;
            bool quitting = false;
            exit.Click += (sender, args) => { quitting = true; app.Close(); };
            app.FormClosing += (sender, args) => {
                if (quitting || app.ShortcutQuit) return;
                args.Cancel = true;
                app.Hide();
            };
            Application.Run(app);
        }
    }
}
public class ShortcutForm : Form {
    public static bool ShortcutOnly = SHORTCUT_ONLY;
    public bool ShortcutQuit;
    protected override bool ProcessCmdKey(ref Message message, Keys keys) {
        if (ShortcutOnly && keys == (Keys.Control | Keys.Q)) {
            ShortcutQuit = true;
            Close();
            return true;
        }
        return base.ProcessCmdKey(ref message, keys);
    }
}
'@
        $fixtureSource = $fixtureSource.Replace('SHORTCUT_ONLY', $shortcut.ToString().ToLowerInvariant())
        Add-Type -OutputAssembly $testExecutable -OutputType WindowsApplication `
            -ReferencedAssemblies System.Windows.Forms, System.Drawing -TypeDefinition $fixtureSource
        $fixtureFamily = if ($shortcut) { 'OpenAI.Codex_2p2nqsd0c76g0' } else { 'Claude_pzs8sxrjxfjjc' }
        $fixtureApp = if ($shortcut) { 'App' } else { 'Claude' }
        function Get-AppxPackage {
            [pscustomobject]@{PackageFamilyName=$fixtureFamily; Version=[version]'5.10.0.0'; PackageFullName='fixture'; InstallLocation=$testFolder}
        }
        function Get-AppxPackageManifest($Package) {
            [pscustomobject]@{Package=[pscustomobject]@{Applications=[pscustomobject]@{
                Application=[pscustomobject]@{Id=$fixtureApp; Executable="$testName.exe"}
            }}}
        }
        function Start-Process($FilePath, $ArgumentList, $WindowStyle) {
            if (!$started.original.HasExited -or $ArgumentList -ne "shell:AppsFolder\$fixtureFamily!$fixtureApp") {
                throw 'Unexpected launch order or target'
            }
            $started.replacement = Microsoft.PowerShell.Management\Start-Process -FilePath $testExecutable -PassThru
        }
        $started.original = Microsoft.PowerShell.Management\Start-Process -FilePath $testExecutable -PassThru
        $readyBy = [DateTime]::UtcNow.AddSeconds(60)
        do {
            $started.original.Refresh()
            if ($started.original.MainWindowHandle -ne 0) { break }
            if ($started.original.HasExited) { throw "Test fixture exited during startup (exit $($started.original.ExitCode))" }
            if ([DateTime]::UtcNow -ge $readyBy) { throw 'Test window failed to start' }
            Start-Sleep -Milliseconds 100
        } while ($true)
        if ($Scenario -eq 'codex-blocked') {
            $rejected = $false
            try { & $restart } catch {
                if ($_.Exception.Message -ne 'Codex quit shortcut blocked: focus') { throw }
                $rejected = $true
            }
            if (!$rejected -or $started.original.HasExited -or $started.replacement) {
                throw 'An unavailable interactive desktop must preserve the original process and refuse relaunch.'
            }
            if ([KorvexorQuitShortcut]::Request($started.original.MainWindowHandle, 0) -ne 'identity') {
                throw 'Window ownership must be checked before sending any keyboard input.'
            }
            Write-Output 'Windows restart guard passed: inaccessible desktop and wrong window owner; original app preserved.'
            return
        }
        & $restart
        if (!$started.original.HasExited -or !$started.replacement -or $started.replacement.HasExited) {
            throw 'Expected the original app to quit through its menu and a replacement to start'
        }
    } finally {
        foreach ($process in @($started.original, $started.replacement)) {
            if ($process -and !$process.HasExited) {
                $process.Kill()
                $process.WaitForExit()
            }
        }
        if ([IO.File]::Exists($testExecutable)) { [IO.File]::Delete($testExecutable) }
        [IO.File]::Delete($testConfig)
        [IO.Directory]::Delete($testFolder)
    }
    Write-Output "Windows restart fixture passed ($Scenario)"
    return
}

$fixture = [pscustomobject]@{closed=$false; launched=$false; folder=$PSScriptRoot; exe=(Join-Path $PSScriptRoot 'Claude.exe'); scenario=$Scenario}
$currentSession = [Diagnostics.Process]::GetCurrentProcess().SessionId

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
    [pscustomobject]@{Path=$null; Id=202; SessionId=($currentSession + 1); MainWindowHandle=0; HasExited=$false}
    if ($fixture.launched) {
        [pscustomobject]@{Path=$fixture.exe; Id=401; SessionId=$currentSession; MainWindowHandle=1; HasExited=$false}
    } elseif (!$fixture.closed) {
        $path = if ($fixture.scenario -eq 'unknown') { $null } else { $fixture.exe }
        $record = [pscustomobject]@{Path=$path; Id=201; SessionId=$currentSession; MainWindowHandle=1; HasExited=$false; Fixture=$fixture}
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
    & $restart
    if ($Scenario -ne 'success' -or !$fixture.closed -or !$fixture.launched) { throw 'Expected the replacement process' }
} catch {
    if ($Scenario -eq 'success' -or $fixture.launched) { throw }
    $expected = if ($Scenario -eq 'refused') { 'Client refused to quit' } else { 'Cannot determine the path of a running client' }
    if ($_.Exception.Message -ne $expected) { throw }
}
Write-Output "Windows restart fixture passed ($Scenario)"
