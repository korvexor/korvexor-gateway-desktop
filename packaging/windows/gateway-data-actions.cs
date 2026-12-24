using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Principal;
using System.Text;
using System.Text.RegularExpressions;
using System.Web.Script.Serialization;
using Microsoft.Deployment.WindowsInstaller;
using Microsoft.Win32;
using FileAttributes = System.IO.FileAttributes;

public static class GatewayDataActions
{
    private const string AppId = "com.korvexor.gateway-desktop";
    private const string OperationLock = "desktop-operation.lock";
    private const string SettingsFile = "settings.json";
    private const string PolicyPath = @"SOFTWARE\Policies\Claude";
    private const string AutostartRunPath = @"Software\Microsoft\Windows\CurrentVersion\Run";
    private const string AutostartApprovedPath = @"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
    private const string AutostartValueName = "KorvexorGatewayDesktop";
    private static readonly string[] Clients = { "codex", "claude", "claude-code", "cursor", "opencode" };
    private static readonly string[] AccountCredentials = { "account-access", "account-refresh", "account-email", "account-auth-origin" };

    [CustomAction]
    public static ActionResult CheckGatewayData(Session session)
    {
        string userSid = session["UserSID"];
        bool allowed = Run(session, false, userSid);
        session["GatewayDataCanBeRemoved"] = allowed ? "1" : "";
        session["GATEWAY_CLEANUP_USER"] = allowed ? userSid : "";
        return ActionResult.Success;
    }

    [CustomAction]
    public static ActionResult RemoveGatewayAutostart(Session session)
    {
        try
        {
            string userSid = session.CustomActionData.ContainsKey("UserSid")
                ? session.CustomActionData["UserSid"]
                : null;
            using (WindowsIdentity identity = WindowsIdentity.GetCurrent())
            {
                if (identity.User == null || string.IsNullOrEmpty(userSid) || identity.User.Value != userSid)
                    return ActionResult.Success;
                RemoveAutostartRegistration(userSid);
            }
        }
        catch (Exception error)
        {
            session.Log("Gateway autostart cleanup skipped: {0}.", error.GetType().Name);
        }
        return ActionResult.Success;
    }

    [CustomAction]
    public static ActionResult RemoveGatewayData(Session session)
    {
        if (!Run(session, true, session.CustomActionData["UserSid"]))
        {
            using (var warning = new Record(0))
            {
                warning.FormatString = "Gateway Desktop was uninstalled, but some local data or saved Gateway keys may remain. Reinstall the application and resolve any connected client or pending recovery before retrying cleanup.";
                session.Message(InstallMessage.User | (InstallMessage)MessageIcon.Warning, warning);
            }
        }
        return ActionResult.Success;
    }

    private static bool Run(Session session, bool remove, string userSid)
    {
        using (WindowsIdentity identity = WindowsIdentity.GetCurrent())
        try
        {
            if (identity.User == null || identity.User.Value != userSid)
                throw new IOException("Windows Installer user differs from the cleanup user");
            string roaming = AppData(Environment.SpecialFolder.ApplicationData, identity.Token);
            string local = AppData(Environment.SpecialFolder.LocalApplicationData, identity.Token);
            string userProfile = KnownFolder(Environment.SpecialFolder.UserProfile, identity.Token);
            string codex = Path.Combine(userProfile, ".codex");
            string claudeCode = Path.Combine(userProfile, ".claude");
            string openCode = Path.Combine(userProfile, ".config", "opencode");

            // Deny concurrent lifecycle changes using the same Windows file lock as Desktop.
            using (FileStream operation = LockDesktopOperation(roaming))
            {
                if (!CanRemoveFiles(roaming, local, codex, claudeCode, openCode) || HasClaudePolicy(userSid))
                {
                    session.Log("Gateway Desktop retained local data because its safe removal could not be verified.");
                    return false;
                }
                if (!remove) return true;

                RemoveGatewayCredentials(DeleteCredential);
                RemoveAutostartRegistration(userSid);
                RemoveData(roaming, local, operation != null);
            }
            if (OperationFileIsPresent(roaming))
                File.Delete(Path.Combine(roaming, OperationLock));
            RemoveEmptyFolder(roaming);
            session.Log("Gateway Desktop removed its local data and saved Gateway keys.");
            return true;
        }
        catch (Exception error)
        {
            // Path details or credentials should never enter Windows Installer logs.
            session.Log("Gateway Desktop local data cleanup stopped: {0}.", error.GetType().Name);
            return false;
        }
    }

    private static string KnownFolder(Environment.SpecialFolder folder, IntPtr token)
    {
        var path = new StringBuilder(260);
        if (SHGetFolderPath(IntPtr.Zero, (int)folder, token, 0, path) != 0 || !Path.IsPathRooted(path.ToString()))
            throw new IOException("Windows user folder unavailable");
        return path.ToString();
    }

    private static string AppData(Environment.SpecialFolder folder, IntPtr token)
    {
        string path = Path.Combine(KnownFolder(folder, token), AppId);
        for (DirectoryInfo part = new DirectoryInfo(path); part != null; part = part.Parent)
            Attributes(part.FullName);
        return path;
    }

    private static FileAttributes? Attributes(string path)
    {
        try
        {
            FileAttributes attributes = File.GetAttributes(path);
            if ((attributes & FileAttributes.ReparsePoint) != 0)
                throw new IOException("Reparse points are outside the cleanup scope");
            return attributes;
        }
        catch (FileNotFoundException) { return null; }
        catch (DirectoryNotFoundException) { return null; }
    }

    private static bool IsDirectory(string path)
    {
        FileAttributes? attributes = Attributes(path);
        if (!attributes.HasValue) return false;
        if ((attributes.Value & FileAttributes.Directory) == 0) throw new IOException("Expected a directory");
        return true;
    }

    private static FileStream LockDesktopOperation(string roaming)
    {
        if (!IsDirectory(roaming) || !OperationFileIsPresent(roaming)) return null;
        var stream = new FileStream(Path.Combine(roaming, OperationLock), FileMode.Open,
            FileAccess.ReadWrite, FileShare.ReadWrite);
        try
        {
            stream.Lock(0, long.MaxValue);
            return stream;
        }
        catch
        {
            stream.Dispose();
            throw;
        }
    }

    private static bool OperationFileIsPresent(string roaming)
    {
        return Attributes(Path.Combine(roaming, OperationLock)).HasValue;
    }

    internal static bool CanRemoveFiles(string roaming, string local, string codex)
    {
        return CanRemoveFiles(roaming, local, codex, null, null);
    }

    internal static bool CanRemoveFiles(string roaming, string local, string codex, string claudeCode, string openCode)
    {
        if (IsDirectory(codex))
        {
            if (Attributes(Path.Combine(codex, ".korvexor-desktop.json")).HasValue) return false;
            string config = Path.Combine(codex, "config.toml");
            if (Attributes(config).HasValue && ReferencesGateway(File.ReadAllText(config))) return false;
        }
        if (!string.IsNullOrEmpty(claudeCode) && IsDirectory(claudeCode))
        {
            if (Attributes(Path.Combine(claudeCode, ".korvexor-claude-code.json")).HasValue) return false;
        }
        if (!string.IsNullOrEmpty(openCode) && IsDirectory(openCode))
        {
            if (Attributes(Path.Combine(openCode, ".korvexor-opencode.json")).HasValue) return false;
        }
        if (IsDirectory(roaming))
        {
            foreach (string path in Directory.EnumerateFileSystemEntries(roaming))
            {
                string name = Path.GetFileName(path);
                if (name == OperationLock || name == SettingsFile)
                {
                    if (IsDirectoryOrMissing(path)) return false;
                    continue;
                }
                bool allowedLifecycle = false;
                foreach (string client in Clients)
                {
                    if (name == client + "-lifecycle.json")
                    {
                        allowedLifecycle = true;
                        break;
                    }
                }
                if (!allowedLifecycle) return false;
                if (IsDirectoryOrMissing(path) || !RestoredRecord(path)) return false;
            }
        }
        if (IsDirectory(local))
        {
            foreach (string path in Directory.EnumerateFileSystemEntries(local))
            {
                string name = Path.GetFileName(path);
                if ((name != "EBWebView" && name != "logs" && name != "updates") || !IsDirectory(path)) return false;
                CheckTree(path);
            }
        }
        return true;
    }

    private static bool ReferencesGateway(string config)
    {
        // Product references are provider keys, URLs or executable paths, so a standalone
        // INI-style comment cannot be a valid reference even in a multiline TOML value.
        string source = Regex.Replace(config, @"(?m)^[ \t]*#[^\r\n]*", "");
        // TOML basic strings may encode the app's name or helper with Unicode escapes or line continuations.
        string expanded = Regex.Replace(source, @"\\(u[0-9a-fA-F]{4}|U[0-9a-fA-F]{8})", match =>
        {
            uint codepoint = Convert.ToUInt32(match.Value.Substring(2), 16);
            return codepoint < 128 ? ((char)codepoint).ToString() : match.Value;
        });
        expanded = Regex.Replace(expanded, @"\\[ \t]*\r?\n[ \t\r\n]*", "");
        return expanded.IndexOf("korvexor", StringComparison.OrdinalIgnoreCase) >= 0;
    }

    private static bool IsDirectoryOrMissing(string path)
    {
        FileAttributes? attributes = Attributes(path);
        return !attributes.HasValue || (attributes.Value & FileAttributes.Directory) != 0;
    }

    private static bool RestoredRecord(string path)
    {
        var record = new JavaScriptSerializer().Deserialize<Dictionary<string, object>>(File.ReadAllText(path));
        // An idle transaction can have past verification metadata even after its client was manually disconnected.
        return record != null && record.Count == 4 &&
            Equals(record["phase"], "idle") &&
            (Equals(record["restart"], "completed") || Equals(record["restart"], "not_required")) &&
            Equals(record["manual_import_confirmed"], false) && record.ContainsKey("verification");
    }

    private static void CheckTree(string directory)
    {
        foreach (string item in Directory.EnumerateFileSystemEntries(directory))
        {
            FileAttributes? attributes = Attributes(item);
            if (attributes.HasValue && (attributes.Value & FileAttributes.Directory) != 0)
                CheckTree(item);
        }
    }

    internal static void RemoveData(string roaming, string local, bool haveOperationLock)
    {
        string webView = Path.Combine(local, "EBWebView");
        if (IsDirectory(webView)) Directory.Delete(webView, true);
        string logs = Path.Combine(local, "logs");
        if (IsDirectory(logs)) Directory.Delete(logs, true);
        string updates = Path.Combine(local, "updates");
        if (IsDirectory(updates)) Directory.Delete(updates, true);
        RemoveEmptyFolder(local);
        string settings = Path.Combine(roaming, SettingsFile);
        if (Attributes(settings).HasValue) File.Delete(settings);
        foreach (string client in Clients)
        {
            string record = Path.Combine(roaming, client + "-lifecycle.json");
            if (Attributes(record).HasValue) File.Delete(record);
        }
        if (!haveOperationLock) RemoveEmptyFolder(roaming);
    }

    internal static void RemoveAutostartRegistration(string userSid)
    {
        if (string.IsNullOrEmpty(userSid)) return;
        using (RegistryKey users = RegistryKey.OpenBaseKey(RegistryHive.Users, RegistryView.Registry64))
        using (RegistryKey user = users.OpenSubKey(userSid))
        {
            if (user == null) return;
            RemoveAutostartValues(user);
        }
    }

    internal static void RemoveAutostartValues(RegistryKey userRoot)
    {
        foreach (string subPath in new[] { AutostartRunPath, AutostartApprovedPath })
        {
            using (RegistryKey key = userRoot.OpenSubKey(subPath, true))
            {
                if (key != null)
                {
                    key.DeleteValue(AutostartValueName, false);
                }
            }
        }
    }

    private static void RemoveEmptyFolder(string path)
    {
        if (IsDirectory(path)) Directory.Delete(path);
    }

    private static bool HasClaudePolicy(string userSid)
    {
        using (RegistryKey users = RegistryKey.OpenBaseKey(RegistryHive.Users, RegistryView.Registry64))
        using (RegistryKey machine = RegistryKey.OpenBaseKey(RegistryHive.LocalMachine, RegistryView.Registry64))
        {
            using (RegistryKey user = users.OpenSubKey(userSid))
            {
                if (user == null) throw new IOException("Windows user registry unavailable");
                return HasClaudeHelper(user) || HasClaudeHelper(machine);
            }
        }
    }

    private static bool HasClaudeHelper(RegistryKey root)
    {
        using (RegistryKey policy = root.OpenSubKey(PolicyPath))
        {
            if (policy == null) return false;
            foreach (string name in new[] { "inferenceCredentialHelper", "inferenceCredentialHelperWindows", "inferenceGatewayBaseUrl" })
            {
                object value = policy.GetValue(name);
                if (value != null && (!(value is string) ||
                    ((string)value).IndexOf("korvexor", StringComparison.OrdinalIgnoreCase) >= 0))
                    return true;
            }
            return false;
        }
    }

    internal static void RemoveGatewayCredentials(Action<string> delete)
    {
        foreach (string client in Clients)
        {
            delete(client + "." + AppId);
            delete(client + "-transaction-backup" + "." + AppId);
        }
        foreach (string slot in AccountCredentials)
        {
            delete(slot + "." + AppId);
        }
    }

    private static void DeleteCredential(string target)
    {
        // keyring's Windows backend uses user.service as the generic credential target.
        if (!CredDelete(target, 1, 0) && Marshal.GetLastWin32Error() != 1168) // ERROR_NOT_FOUND
            throw new IOException("Windows Credential Manager could not remove a Gateway key");
    }

    [DllImport("advapi32.dll", SetLastError = true, CharSet = CharSet.Unicode, ExactSpelling = true, EntryPoint = "CredDeleteW")]
    private static extern bool CredDelete(string target, uint type, uint flags);

    [DllImport("shell32.dll", CharSet = CharSet.Unicode, EntryPoint = "SHGetFolderPathW")]
    private static extern int SHGetFolderPath(IntPtr window, int folder, IntPtr token, uint flags, StringBuilder path);
}
