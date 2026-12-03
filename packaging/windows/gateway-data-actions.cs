using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Principal;
using System.Text;
using System.Web.Script.Serialization;
using Microsoft.Deployment.WindowsInstaller;
using Microsoft.Win32;
using FileAttributes = System.IO.FileAttributes;

public static class GatewayDataActions
{
    private const string AppId = "com.korvexor.gateway-desktop";
    private const string OperationLock = "desktop-operation.lock";
    private const string PolicyPath = @"SOFTWARE\Policies\Claude";
    private static readonly string[] Clients = { "codex", "claude" };

    [CustomAction]
    public static ActionResult CheckGatewayData(Session session)
    {
        session["GatewayDataCanBeRemoved"] = Run(session, false, session["UserSID"]) ? "1" : "";
        return ActionResult.Success;
    }

    [CustomAction]
    public static ActionResult RemoveGatewayData(Session session)
    {
        Run(session, true, session.CustomActionData["UserSid"]);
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
            string codex = Path.Combine(KnownFolder(Environment.SpecialFolder.UserProfile, identity.Token), ".codex");

            // Deny concurrent lifecycle changes using the same Windows file lock as Desktop.
            using (FileStream operation = LockDesktopOperation(roaming))
            {
                if (!CanRemoveFiles(roaming, local, codex) || HasClaudePolicy(userSid) || HasGatewayCredential())
                {
                    session.Log("Gateway Desktop retained local data because its safe removal could not be verified.");
                    return false;
                }
                if (!remove) return true;

                RemoveData(roaming, local, operation != null);
            }
            if (OperationFileIsPresent(roaming))
                File.Delete(Path.Combine(roaming, OperationLock));
            RemoveEmptyFolder(roaming);
            session.Log("Gateway Desktop removed its local data.");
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
        if (IsDirectory(codex))
        {
            if (Attributes(Path.Combine(codex, ".korvexor-desktop.json")).HasValue) return false;
            string config = Path.Combine(codex, "config.toml");
            if (Attributes(config).HasValue &&
                File.ReadAllText(config).IndexOf("korvexor", StringComparison.OrdinalIgnoreCase) >= 0)
                return false;
        }
        if (IsDirectory(roaming))
        {
            foreach (string path in Directory.EnumerateFileSystemEntries(roaming))
            {
                string name = Path.GetFileName(path);
                if (name == OperationLock)
                {
                    if (IsDirectoryOrMissing(path)) return false;
                    continue;
                }
                if (name != "codex-lifecycle.json" && name != "claude-lifecycle.json") return false;
                if (IsDirectoryOrMissing(path) || !RestoredRecord(path)) return false;
            }
        }
        if (IsDirectory(local))
        {
            foreach (string path in Directory.EnumerateFileSystemEntries(local))
            {
                if (Path.GetFileName(path) != "EBWebView" || !IsDirectory(path)) return false;
                CheckTree(path);
            }
        }
        return true;
    }

    private static bool IsDirectoryOrMissing(string path)
    {
        FileAttributes? attributes = Attributes(path);
        return !attributes.HasValue || (attributes.Value & FileAttributes.Directory) != 0;
    }

    private static bool RestoredRecord(string path)
    {
        var record = new JavaScriptSerializer().Deserialize<Dictionary<string, object>>(File.ReadAllText(path));
        // Match only the fully settled record written by Desktop after restoration.
        return record != null && record.Count == 4 &&
            Equals(record["phase"], "idle") &&
            (Equals(record["restart"], "completed") || Equals(record["restart"], "not_required")) &&
            Equals(record["manual_import_confirmed"], false) && record["verification"] == null;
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
        RemoveEmptyFolder(local);
        foreach (string client in Clients)
        {
            string record = Path.Combine(roaming, client + "-lifecycle.json");
            if (Attributes(record).HasValue) File.Delete(record);
        }
        if (!haveOperationLock) RemoveEmptyFolder(roaming);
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
            foreach (string name in new[] { "inferenceCredentialHelper", "inferenceCredentialHelperWindows" })
            {
                object value = policy.GetValue(name);
                if (value != null && (!(value is string) ||
                    ((string)value).IndexOf("korvexor", StringComparison.OrdinalIgnoreCase) >= 0))
                    return true;
            }
            return false;
        }
    }

    private static bool HasGatewayCredential()
    {
        foreach (string client in Clients)
        {
            if (HasCredential(client) || HasCredential(client + "-transaction-backup")) return true;
        }
        return false;
    }

    private static bool HasCredential(string account)
    {
        IntPtr credential;
        // keyring's Windows backend uses user.service as the generic credential target.
        if (CredRead(account + "." + AppId, 1, 0, out credential))
        {
            CredFree(credential);
            return true;
        }
        return Marshal.GetLastWin32Error() != 1168; // ERROR_NOT_FOUND
    }

    [DllImport("advapi32.dll", SetLastError = true, CharSet = CharSet.Unicode, EntryPoint = "CredReadW")]
    private static extern bool CredRead(string target, uint type, uint flags, out IntPtr credential);

    [DllImport("advapi32.dll")]
    private static extern void CredFree(IntPtr credential);

    [DllImport("shell32.dll", CharSet = CharSet.Unicode, EntryPoint = "SHGetFolderPathW")]
    private static extern int SHGetFolderPath(IntPtr window, int folder, IntPtr token, uint flags, StringBuilder path);
}
