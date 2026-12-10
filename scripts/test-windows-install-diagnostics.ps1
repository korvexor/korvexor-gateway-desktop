param(
    [string] $Msi,
    [string] $WixDirectory = (Join-Path $env:LOCALAPPDATA 'tauri/WixTools314')
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$source = Join-Path $repo 'packaging/windows/gateway-install-diagnostics.cs'
if (!(Test-Path -LiteralPath $source)) { throw 'Install diagnostics helper is missing.' }
$fixture = Join-Path $repo ('target/install-diagnostics-tests/' + [Guid]::NewGuid())
New-Item -ItemType Directory -Path $fixture | Out-Null
$sdk = Join-Path $WixDirectory 'sdk'
if (!(Test-Path -LiteralPath $sdk)) { $sdk = Join-Path (Split-Path -Parent $WixDirectory) 'sdk' }
$dtf = Join-Path $sdk 'Microsoft.Deployment.WindowsInstaller.dll'
Copy-Item -LiteralPath $dtf -Destination $fixture
$runner = Join-Path $fixture 'DiagnosticsTests.cs'
@'
using System;
using System.IO;

static class DiagnosticsTests
{
    static int Main(string[] args)
    {
        string root = args[0];
        string source = Path.Combine(root, "active.log");
        string local = Path.Combine(root, "local");
        using (var writer = new FileStream(source, FileMode.CreateNew, FileAccess.Write, FileShare.ReadWrite | FileShare.Delete))
        using (var text = new StreamWriter(writer))
        {
            text.WriteLine("InstallFiles: intentional fixture failure; rollback completed.");
            text.Flush();
            string saved = GatewayInstallDiagnostics.Preserve(source, local);
            string expected = Path.Combine(local, "com.korvexor.gateway-desktop", "logs", "install") + Path.DirectorySeparatorChar;
            Require(saved.StartsWith(expected, StringComparison.OrdinalIgnoreCase), "Log must be preserved below the fixed user directory.");
            Require(File.ReadAllText(saved).Contains("rollback completed"), "Preservation must read a log still open for writing.");
            text.WriteLine("Additional diagnostic detail.");
            text.Flush();
            string second = GatewayInstallDiagnostics.Preserve(source, local);
            Require(second != saved && File.ReadAllText(second).Contains("Additional diagnostic detail"), "Repeated preservation must capture new content without replacing old evidence.");
        }
        File.Delete(source);
        Require(Directory.GetFiles(Path.Combine(local, "com.korvexor.gateway-desktop", "logs", "install")).Length == 2,
            "Logs must survive deletion of MSI temporary evidence.");
        string blocked = Path.Combine(root, "blocked");
        File.WriteAllText(blocked, "existing user data");
        ExpectFailure(delegate { GatewayInstallDiagnostics.Preserve(blocked, blocked); }, "A file must not become a log parent.");
        Require(File.ReadAllText(blocked) == "existing user data", "Existing user files must not be overwritten.");
        ExpectFailure(delegate { GatewayInstallDiagnostics.Preserve(Path.Combine(root, "missing.log"), local); }, "A missing source must fail safely.");
        Require(Directory.GetFiles(Path.Combine(local, "com.korvexor.gateway-desktop", "logs", "install")).Length == 2,
            "Missing source must not create misleading empty log files.");
        ExpectFailure(delegate { GatewayInstallDiagnostics.Preserve(blocked, args[1]); }, "A junction ancestor must be rejected.");
        Require(Directory.GetFiles(args[2], "*", SearchOption.AllDirectories).Length == 0,
            "Rejected junction must not redirect writes.");
        Require(!GatewayInstallDiagnostics.IsInvokingUser("S-1-5-18"), "System identity must never receive user logs.");
        Require(!GatewayInstallDiagnostics.IsInvokingUser(""), "Unknown installer identity must fail closed.");
        if (args.Length > 3 && args[3].Length > 0) CheckPackage(args[3]);
        Console.WriteLine("Install diagnostics fixtures passed: active writer, persistent evidence, repeat snapshots, missing source, file parent, junction parent, user identity.");
        return 0;
    }
    static void Require(bool condition, string message) { if (!condition) throw new Exception(message); }
    static void CheckPackage(string path)
    {
        using (var db = new Microsoft.Deployment.WindowsInstaller.Database(path,
            Microsoft.Deployment.WindowsInstaller.DatabaseOpenMode.ReadOnly))
        {
            using (var view = db.OpenView("SELECT `Type` FROM `CustomAction` WHERE `Action` = 'ValidateGatewayInstallDirectory'"))
            {
                view.Execute();
                using (var action = view.Fetch())
                    Require(action != null && action.GetInteger(1) == 3073,
                        "Execution path validation must be a checked deferred DLL action without impersonation (3073).");
            }
            int initialize = ActionSequence(db, "InstallInitialize");
            int validate = ActionSequence(db, "ValidateGatewayInstallDirectory");
            Require(initialize < validate && validate < ActionSequence(db, "InstallFiles"),
                "Execution path validation must run inside the elevated transaction before files are installed.");
            using (var view = db.OpenView("SELECT `Action`, `Type`, `Target` FROM `CustomAction` WHERE `Source` = 'ValidateGatewayInstallDirectory'"))
            {
                view.Execute();
                using (var setter = view.Fetch())
                    Require(setter != null && setter.GetInteger(2) == 51 && setter.GetString(3) == "[INSTALLDIR]" &&
                        ActionSequence(db, setter.GetString(1)) < validate,
                        "The selected path must be captured as raw CustomActionData before deferred validation.");
            }
            string[] dialogs = { "GatewayFatalError", "GatewayUserExit", "GatewayExitDialog" };
            for (int i = 0; i < dialogs.Length; ++i)
            {
                string dialog = dialogs[i];
                using (var view = db.OpenView("SELECT `Event`, `Argument`, `Ordering` FROM `ControlEvent` WHERE `Dialog_` = '" + dialog + "' AND `Control_` = 'Finish' ORDER BY `Ordering`"))
                {
                    view.Execute();
                    using (var first = view.Fetch())
                        Require(first != null && first.GetString(1) == "DoAction" && first.GetString(2) == "PreserveGatewayInstallLog" && first.GetInteger(3) == 1,
                            dialog + " must preserve logs before any Finish close event.");
                    using (var second = view.Fetch())
                        Require(second != null && second.GetString(1) == "EndDialog" && second.GetInteger(3) == 2,
                            dialog + " must close only after preserving logs.");
                    using (var extra = view.Fetch()) Require(extra == null, dialog + " must not inherit another Finish event.");
                }
                using (var view = db.OpenView("SELECT `Attributes` FROM `Control` WHERE `Dialog_` = '" + dialog + "' AND `Control` = 'OpenLogs'"))
                {
                    view.Execute();
                    using (var control = view.Fetch())
                        Require(control != null && (control.GetInteger(1) & 3) == 3, dialog + " must expose an enabled Open logs button.");
                }
                foreach (string sequence in new[] { "InstallUISequence", "AdminUISequence" })
                using (var view = db.OpenView("SELECT `Sequence` FROM `" + sequence + "` WHERE `Action` = '" + dialog + "'"))
                {
                    view.Execute();
                    using (var action = view.Fetch())
                        Require(action != null && action.GetInteger(1) == i - 3, sequence + " must route its terminal result to " + dialog);
                }
            }
        }
        Console.WriteLine("Built MSI tables passed: elevated deferred path validation, captured path, visible Open logs buttons, and ordered log preservation.");
    }
    static int ActionSequence(Microsoft.Deployment.WindowsInstaller.Database db, string action)
    {
        using (var view = db.OpenView("SELECT `Sequence` FROM `InstallExecuteSequence` WHERE `Action` = '" + action + "'"))
        {
            view.Execute();
            using (var record = view.Fetch())
            {
                Require(record != null, "Missing execution action: " + action);
                return record.GetInteger(1);
            }
        }
    }
    static void ExpectFailure(Action action, string message)
    {
        try { action(); }
        catch (IOException) { return; }
        catch (UnauthorizedAccessException) { return; }
        throw new Exception(message);
    }
}
'@ | Set-Content -LiteralPath $runner -Encoding utf8
$outside = Join-Path $fixture 'outside'
$junction = Join-Path $fixture 'junction'
New-Item -ItemType Directory -Path $outside | Out-Null
New-Item -ItemType Junction -Path $junction -Target $outside | Out-Null
$csc = Join-Path $env:SystemRoot 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
$exe = Join-Path $fixture 'DiagnosticsTests.exe'
& $csc /nologo /target:exe /optimize+ "/out:$exe" "/reference:$dtf" $source $runner
if ($LASTEXITCODE -ne 0) { throw 'Install diagnostics fixtures did not compile.' }
$package = if ($Msi) { (Resolve-Path -LiteralPath $Msi).Path } else { '' }
& $exe $fixture (Join-Path $junction 'redirected') $outside $package
if ($LASTEXITCODE -ne 0) { throw 'Install diagnostics fixtures failed.' }
