$ErrorActionPreference = 'Stop'
switch ($env:KORVEXOR_DESKTOP_CLIENT) {
    'codex' {
        $knownPackages = @('OpenAI.Codex_2p2nqsd0c76g0', 'OpenAI.ChatGPT-Desktop_2p2nqsd0c76g0')
    }
    'claude' {
        $knownPackages = @('Claude_pzs8sxrjxfjjc')
    }
    default { throw 'Unknown client' }
}

$package = Get-AppxPackage | Where-Object { $_.PackageFamilyName -in $knownPackages } |
    Sort-Object { [array]::IndexOf($knownPackages, $_.PackageFamilyName) } | Select-Object -First 1
if (!$package) { throw 'Official package not installed' }
if ($env:KORVEXOR_DESKTOP_CLIENT -eq 'claude' -and [version]$package.Version -lt [version]'4.16336.0.0') {
    throw 'This Claude Desktop package needs an update'
}
if ($env:KORVEXOR_DESKTOP_ACTION -eq 'detect') {
    $package.Version.ToString()
    exit 0
}
if ($env:KORVEXOR_DESKTOP_ACTION -ne 'restart') { throw 'Unknown action' }

$manifest = Get-AppxPackageManifest -Package $package.PackageFullName
$appId = if ($env:KORVEXOR_DESKTOP_CLIENT -eq 'claude') { 'Claude' } else { 'App' }
$application = $manifest.Package.Applications.Application |
    Where-Object { $_.Id -eq $appId -and $_.Executable } | Select-Object -First 1
if (!$application -or !$package.InstallLocation) { throw 'Official executable unavailable' }
$executable = [IO.Path]::GetFullPath((Join-Path $package.InstallLocation $application.Executable))
$processName = [IO.Path]::GetFileNameWithoutExtension($executable)
$sessionId = [Diagnostics.Process]::GetCurrentProcess().SessionId
function Get-TargetProcess {
    foreach ($candidate in @(Get-Process -Name $processName -ErrorAction SilentlyContinue)) {
        if ($candidate.SessionId -ne $sessionId -or $candidate.HasExited) { continue }
        if (!$candidate.Path) { throw 'Cannot determine the path of a running client' }
        if ($candidate.Path -eq $executable) { $candidate }
    }
}
function Start-Client {
    $explorer = Join-Path $env:SystemRoot 'explorer.exe'
    Start-Process -FilePath $explorer -ArgumentList "shell:AppsFolder\$($package.PackageFamilyName)!$appId" -WindowStyle Hidden
}

function Request-CodexQuitShortcut($process) {
    # Codex's frameless window does not expose an accessible File menu. Its official
    # Ctrl+Q command requests app.quit(), including the client's own quit confirmation.
    Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
    $window = [Windows.Automation.AutomationElement]::FromHandle($process.MainWindowHandle)
    if ($window.Current.ProcessId -ne $process.Id) { throw 'Codex quit shortcut blocked: identity' }
    try { $window.SetFocus() } catch [InvalidOperationException] { }
    if (!('KorvexorQuitShortcut' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Threading;
public static class KorvexorQuitShortcut {
    [StructLayout(LayoutKind.Sequential)] struct Keyboard { public ushort Key, Scan; public uint Flags, Time; public UIntPtr Extra; }
    [StructLayout(LayoutKind.Sequential)] struct Mouse { public int X, Y; public uint Data, Flags, Time; public UIntPtr Extra; }
    [StructLayout(LayoutKind.Explicit)] struct Payload {
        [FieldOffset(0)] public Keyboard Keyboard;
        [FieldOffset(0)] public Mouse Mouse;
    }
    [StructLayout(LayoutKind.Sequential)] struct Input { public uint Type; public Payload Data; }
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] static extern bool IsIconic(IntPtr window);
    [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr window);
    [DllImport("user32.dll")] static extern bool ShowWindowAsync(IntPtr window, int command);
    [DllImport("user32.dll")] static extern short GetAsyncKeyState(int key);
    [DllImport("user32.dll", SetLastError=true)] static extern uint SendInput(uint count, Input[] inputs, int size);
    static Input Key(ushort key, bool up) {
        return new Input { Type = 1, Data = new Payload { Keyboard = new Keyboard { Key = key, Flags = up ? 2u : 0u } } };
    }
    public static string Request(IntPtr window, uint process) {
        uint owner;
        if (window == IntPtr.Zero || GetWindowThreadProcessId(window, out owner) == 0 || owner != process)
            return "identity";
        if (!IsWindowEnabled(window)) return "dialog";
        if (IsIconic(window)) ShowWindowAsync(window, 9);
        SetForegroundWindow(window);
        for (int i = 0; i < 10 && GetForegroundWindow() != window; ++i) Thread.Sleep(50);
        if (GetForegroundWindow() != window) return "focus";
        // Never release or modify keys the user is currently holding.
        foreach (int key in new[] { 0x10, 0x11, 0x12, 0x5B, 0x5C, 0x51 })
            if ((GetAsyncKeyState(key) & 0x8000) != 0) return "keys";
        GetWindowThreadProcessId(window, out owner);
        if (owner != process || GetForegroundWindow() != window) return "focus";
        var keys = new[] { Key(0x11, false), Key(0x51, false), Key(0x51, true), Key(0x11, true) };
        uint sent = SendInput(4, keys, Marshal.SizeOf(typeof(Input)));
        if (sent == 4) return "sent";
        if (sent > 0) {
            var release = new[] { Key(0x51, true), Key(0x11, true) };
            SendInput(2, release, Marshal.SizeOf(typeof(Input)));
        }
        return "input";
    }
}
'@
    }
    $result = [KorvexorQuitShortcut]::Request($process.MainWindowHandle, $process.Id)
    if ($result -ne 'sent') { throw "Codex quit shortcut blocked: $result" }
    return $true
}

function Invoke-ExitMenuItem($container, $menuItem, $processId) {
    $quitLabels = @(
        'Quit', 'Exit', 'Quit ChatGPT', 'Quit Codex', 'Quit Claude', 'Exit ChatGPT', 'Exit Codex', 'Exit Claude',
        '退出', '退出应用', '退出应用程序', '退出 ChatGPT', '退出 Codex', '退出 Claude',
        '結束', '結束應用程式', '結束 ChatGPT', '結束 Codex', '結束 Claude',
        '終了', 'ChatGPTを終了', 'Codexを終了', 'Claudeを終了',
        'Quitter', 'Quitter ChatGPT', 'Quitter Codex', 'Quitter Claude', 'Beenden', 'Anwendung beenden', 'Salir'
    )
    foreach ($item in $container.FindAll([Windows.Automation.TreeScope]::Descendants, $menuItem)) {
        $details = $item.Current
        if ($details.ProcessId -ne $processId -or $details.IsOffscreen -or !$details.IsEnabled) { continue }
        $label = ([string]$details.Name -split "`t")[0].Replace('&', '').Trim()
        # Match explicit application-quit commands; never invoke logout or close-window actions.
        if ($details.AcceleratorKey -ne 'Ctrl+Q' -and $label -notin $quitLabels) { continue }
        $invoke = $null
        if ($item.TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern, [ref]$invoke)) {
            $invoke.Invoke()
            return $true
        }
    }
    return $false
}

function Request-ClientQuit($process) {
    Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
    try {
        $window = [Windows.Automation.AutomationElement]::FromHandle($process.MainWindowHandle)
        if ($window.Current.ProcessId -ne $process.Id) { return $false }
        $kind = [Windows.Automation.AutomationElement]::ControlTypeProperty
        $menuBar = $window.FindFirst([Windows.Automation.TreeScope]::Descendants, [Windows.Automation.PropertyCondition]::new($kind, [Windows.Automation.ControlType]::MenuBar))
        if (!$menuBar) { return $false }
        $menuItem = [Windows.Automation.PropertyCondition]::new($kind, [Windows.Automation.ControlType]::MenuItem)
        # File is the first menu on both supported clients. Its accessible name is localized.
        $file = $menuBar.FindFirst([Windows.Automation.TreeScope]::Children, $menuItem)
        $expand = $null
        if (!$file -or !$file.TryGetCurrentPattern([Windows.Automation.ExpandCollapsePattern]::Pattern, [ref]$expand)) { return $false }
        $expand.Expand()
        $owned = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ProcessIdProperty, $process.Id)
        $desktop = [Windows.Automation.AutomationElement]::RootElement
        for ($attempt = 0; $attempt -lt 10; $attempt++) {
            # Electron can expose an open menu in a separate top-level window.
            foreach ($root in $desktop.FindAll([Windows.Automation.TreeScope]::Children, $owned)) {
                if (Invoke-ExitMenuItem $root $menuItem $process.Id) { return $true }
            }
            Start-Sleep -Milliseconds 100
        }
        $expand.Collapse()
    } catch [Windows.Automation.ElementNotAvailableException] {
        return $process.HasExited
    }
    return $false
}

$running = @(Get-TargetProcess)
$previousIds = @($running | Select-Object -ExpandProperty Id)
$windows = @($running | Where-Object MainWindowHandle -ne 0)
if ($running.Count -gt 0 -and $windows.Count -eq 0) {
    # Activate a tray-only app to expose its menu, then verify it really exits before relaunching.
    Start-Client
    $revealDeadline = [DateTime]::UtcNow.AddSeconds(6)
    do {
        $running = @(Get-TargetProcess)
        $previousIds += @($running | Select-Object -ExpandProperty Id)
        $windows = @($running | Where-Object MainWindowHandle -ne 0)
        if ($windows.Count -gt 0 -or $running.Count -eq 0) { break }
        Start-Sleep -Milliseconds 250
    } while ([DateTime]::UtcNow -lt $revealDeadline)
}
foreach ($process in $windows) {
    if ($process.HasExited) { continue }
    if ($env:KORVEXOR_DESKTOP_CLIENT -eq 'codex') {
        $null = Request-CodexQuitShortcut $process
        # Quit applies to the entire app; do not send a second shortcut to another window.
        break
    }
    if (!(Request-ClientQuit $process) -and !$process.CloseMainWindow() -and !$process.HasExited) {
        throw 'Client refused to quit'
    }
}
$quitDeadline = [DateTime]::UtcNow.AddSeconds(12)
while (@(Get-TargetProcess).Count -gt 0) {
    if ([DateTime]::UtcNow -ge $quitDeadline) { throw 'Client is still running' }
    Start-Sleep -Milliseconds 250
}
Start-Client
$launchDeadline = [DateTime]::UtcNow.AddSeconds(22)
do {
    $launched = @(Get-TargetProcess | Where-Object { $_.Id -notin $previousIds -and $_.MainWindowHandle -ne 0 })
    if ($launched.Count -gt 0) { return }
    Start-Sleep -Milliseconds 250
} while ([DateTime]::UtcNow -lt $launchDeadline)
throw 'New client window not detected'
