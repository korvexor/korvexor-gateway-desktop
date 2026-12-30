using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Principal;
using System.Text;
using System.Text.RegularExpressions;
using System.Web.Script.Serialization;
using Microsoft.Deployment.WindowsInstaller;
using Microsoft.Win32;
using Microsoft.Win32.SafeHandles;
using FileAttributes = System.IO.FileAttributes;

public static class GatewayDataActions
{
    private const string AppId = "com.korvexor.gateway-desktop";
    private const string UnifiedDirName = "korvexor";
    private const string OperationLock = "desktop-operation.lock";
    private const string SettingsFile = "settings.json";
    private const string PolicyPath = @"SOFTWARE\Policies\Claude";
    private const string AutostartRunPath = @"Software\Microsoft\Windows\CurrentVersion\Run";
    private const string AutostartApprovedPath = @"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
    private const string AutostartValueName = "KorvexorGatewayDesktop";
    private static readonly string[] Clients = { "codex", "claude", "claude-code", "cursor", "opencode" };
    private static readonly string[] AccountCredentials = { "account-access", "account-refresh", "account-email", "account-auth-origin" };
    private static readonly string[] WhitelistedSubdirs = { "EBWebView", "logs", "downloads", "updates", "cache" };
    private static readonly string[] StateDbFiles = { "state.db", "state.db-wal", "state.db-shm", "state.db-journal" };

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
                if (identity.User == null || identity.IsSystem || string.IsNullOrEmpty(userSid) || identity.User.Value != userSid)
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
        var ancestorPins = new List<SafeFileHandle>();
        var rootPins = new List<SafeFileHandle>();
        using (WindowsIdentity identity = WindowsIdentity.GetCurrent())
        try
        {
            if (identity.User == null || identity.IsSystem || string.IsNullOrEmpty(userSid) || identity.User.Value != userSid)
                throw new IOException("Windows Installer user differs from the cleanup user");
            string unified = AppFolder(Environment.SpecialFolder.LocalApplicationData, UnifiedDirName, identity.Token, ancestorPins, rootPins);
            string legacyRoaming = AppFolder(Environment.SpecialFolder.ApplicationData, AppId, identity.Token, ancestorPins, rootPins);
            string legacyLocal = AppFolder(Environment.SpecialFolder.LocalApplicationData, AppId, identity.Token, ancestorPins, rootPins);
            string userProfile = KnownFolder(Environment.SpecialFolder.UserProfile, identity.Token);
            string codex = Path.Combine(userProfile, ".codex");
            string claudeCode = Path.Combine(userProfile, ".claude");
            string openCode = Path.Combine(userProfile, ".config", "opencode");

            // Deny concurrent lifecycle changes using the same Windows file lock as Desktop
            // while directory handles stay pinned against renames/junction swaps.
            using (FileStream unifiedLock = LockDesktopOperation(unified))
            using (FileStream legacyLock = LockDesktopOperation(legacyRoaming))
            {
                if (!CanRemoveFiles(unified, legacyRoaming, legacyLocal, codex, claudeCode, openCode) || HasClaudePolicy(userSid))
                {
                    session.Log("Gateway Desktop retained local data because its safe removal could not be verified.");
                    return false;
                }
                if (!remove) return true;

                RemoveGatewayCredentials(DeleteCredential);
                RemoveAutostartRegistration(userSid);
                RemoveDataContents(unified, legacyRoaming, legacyLocal);
            }

            // Delete operation locks while unified/legacyRoaming roots are still pinned.
            if (OperationFileIsPresent(unified))
                File.Delete(Path.Combine(unified, OperationLock));
            if (OperationFileIsPresent(legacyRoaming))
                File.Delete(Path.Combine(legacyRoaming, OperationLock));

            // Release pins on the target folders themselves (keeping all ancestors pinned)
            // so RemoveDirectoryW can remove the now-empty directories non-recursively.
            DisposeHandles(rootPins);
            RemoveEmptyFolder(unified);
            RemoveEmptyFolder(legacyLocal);
            RemoveEmptyFolder(legacyRoaming);
            session.Log("Gateway Desktop removed its local data and saved Gateway keys.");
            return true;
        }
        catch (Exception error)
        {
            // Path details or credentials should never enter Windows Installer logs.
            session.Log("Gateway Desktop local data cleanup stopped: {0}.", error.GetType().Name);
            return false;
        }
        finally
        {
            DisposeHandles(rootPins);
            DisposeHandles(ancestorPins);
        }
    }

    private static string KnownFolder(Environment.SpecialFolder folder, IntPtr token)
    {
        var path = new StringBuilder(260);
        if (SHGetFolderPath(IntPtr.Zero, (int)folder, token, 0, path) != 0 || !Path.IsPathRooted(path.ToString()))
            throw new IOException("Windows user folder unavailable");
        return path.ToString();
    }

    private static string AppFolder(
        Environment.SpecialFolder folder,
        string childName,
        IntPtr token,
        List<SafeFileHandle> ancestorPins,
        List<SafeFileHandle> rootPins)
    {
        string path = Path.Combine(KnownFolder(folder, token), childName);
        return PinRootForRemoval(path, ancestorPins, rootPins);
    }

    private static string PinRootForRemoval(
        string path,
        List<SafeFileHandle> ancestorPins,
        List<SafeFileHandle> rootPins)
    {
        if (string.IsNullOrEmpty(path)) return null;
        string parent = Path.GetDirectoryName(path);
        if (string.IsNullOrEmpty(parent) || !PinAllAncestors(new DirectoryInfo(parent), ancestorPins))
            return null;
        SafeFileHandle leaf = TryPinDirectory(path);
        if (leaf == null) return null;
        rootPins.Add(leaf);
        return path;
    }

    private static void DisposeHandles(List<SafeFileHandle> handles)
    {
        for (int i = handles.Count - 1; i >= 0; --i)
        {
            if (handles[i] != null && !handles[i].IsClosed)
                handles[i].Dispose();
        }
        handles.Clear();
    }

    private static bool PinAllAncestors(DirectoryInfo directory, List<SafeFileHandle> pins)
    {
        if (directory.Root.FullName.Length != 3 || new DriveInfo(directory.Root.FullName).DriveType != DriveType.Fixed)
            throw new IOException("A local fixed directory is required");
        var chain = new Stack<DirectoryInfo>();
        for (DirectoryInfo part = directory; part != null; part = part.Parent)
            chain.Push(part);
        while (chain.Count > 0)
        {
            DirectoryInfo current = chain.Pop();
            SafeFileHandle handle = TryPinDirectory(current.FullName);
            if (handle == null) return false;
            pins.Add(handle);
        }
        return true;
    }

    private static SafeFileHandle TryPinDirectory(string path)
    {
        // FILE_SHARE_READ | FILE_SHARE_WRITE (denying FILE_SHARE_DELETE) blocks renames
        // and junction swaps while FILE_FLAG_OPEN_REPARSE_POINT inspects the entry itself.
        SafeFileHandle handle = CreateFile(
            path,
            0x80,
            FileShare.ReadWrite,
            IntPtr.Zero,
            FileMode.Open,
            0x02000000 | 0x00200000,
            IntPtr.Zero);
        if (handle.IsInvalid)
        {
            int error = Marshal.GetLastWin32Error();
            handle.Dispose();
            if (error == 2 || error == 3) return null; // ERROR_FILE_NOT_FOUND / ERROR_PATH_NOT_FOUND
            throw new IOException("Cannot lock cleanup directory", new Win32Exception(error));
        }
        try
        {
            FileAttributeTag info;
            if (!GetFileInformationByHandleEx(handle, 9, out info, 8))
                throw new IOException("Cannot inspect cleanup directory");
            const uint DirectoryAttribute = 0x10, ReparsePointAttribute = 0x400;
            if ((info.Attributes & ReparsePointAttribute) != 0)
                throw new IOException("Reparse points are outside the cleanup scope");
            if ((info.Attributes & DirectoryAttribute) == 0)
                throw new IOException("Expected a directory");
            return handle;
        }
        catch
        {
            handle.Dispose();
            throw;
        }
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
        if (string.IsNullOrEmpty(path)) return false;
        FileAttributes? attributes = Attributes(path);
        if (!attributes.HasValue) return false;
        if ((attributes.Value & FileAttributes.Directory) == 0) throw new IOException("Expected a directory");
        return true;
    }

    private static FileStream LockDesktopOperation(string dataDir)
    {
        if (!IsDirectory(dataDir) || !OperationFileIsPresent(dataDir)) return null;
        var stream = new FileStream(Path.Combine(dataDir, OperationLock), FileMode.Open,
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

    private static bool OperationFileIsPresent(string dataDir)
    {
        return !string.IsNullOrEmpty(dataDir) && Attributes(Path.Combine(dataDir, OperationLock)).HasValue;
    }

    private static bool IsWhitelistedSubdir(string name)
    {
        foreach (string subdir in WhitelistedSubdirs)
        {
            if (name == subdir) return true;
        }
        return false;
    }

    private static bool IsClientLifecycleFile(string name)
    {
        foreach (string client in Clients)
        {
            if (name == client + "-lifecycle.json") return true;
        }
        return false;
    }

    private static bool IsStateDbFile(string name)
    {
        foreach (string dbFile in StateDbFiles)
        {
            if (name == dbFile) return true;
        }
        return false;
    }

    internal static bool CanRemoveFiles(string roaming, string local, string codex)
    {
        return CanRemoveFiles(null, roaming, local, codex, null, null);
    }

    internal static bool CanRemoveFiles(string roaming, string local, string codex, string claudeCode, string openCode)
    {
        return CanRemoveFiles(null, roaming, local, codex, claudeCode, openCode);
    }

    internal static bool CanRemoveFiles(
        string unified,
        string legacyRoaming,
        string legacyLocal,
        string codex,
        string claudeCode,
        string openCode)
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
        if (IsDirectory(unified))
        {
            foreach (string path in Directory.EnumerateFileSystemEntries(unified))
            {
                string name = Path.GetFileName(path);
                if (name == OperationLock || name == SettingsFile || IsStateDbFile(name))
                {
                    if (IsDirectoryOrMissing(path)) return false;
                    continue;
                }
                if (IsClientLifecycleFile(name))
                {
                    if (IsDirectoryOrMissing(path) || !RestoredRecord(path)) return false;
                    continue;
                }
                if (IsWhitelistedSubdir(name))
                {
                    if (!IsDirectory(path)) return false;
                    CheckTree(path);
                    continue;
                }
                return false;
            }
        }
        if (IsDirectory(legacyRoaming))
        {
            foreach (string path in Directory.EnumerateFileSystemEntries(legacyRoaming))
            {
                string name = Path.GetFileName(path);
                if (name == OperationLock || name == SettingsFile || IsStateDbFile(name))
                {
                    if (IsDirectoryOrMissing(path)) return false;
                    continue;
                }
                if (!IsClientLifecycleFile(name)) return false;
                if (IsDirectoryOrMissing(path) || !RestoredRecord(path)) return false;
            }
        }
        if (IsDirectory(legacyLocal))
        {
            foreach (string path in Directory.EnumerateFileSystemEntries(legacyLocal))
            {
                string name = Path.GetFileName(path);
                if (!IsWhitelistedSubdir(name) || !IsDirectory(path)) return false;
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
        if (record == null) return false;
        int expectedCount = record.ContainsKey("last_latency_ms") ? 5 : 4;
        // An idle transaction can have past verification metadata even after its client was manually disconnected.
        return record.Count == expectedCount &&
            record.ContainsKey("phase") && Equals(record["phase"], "idle") &&
            record.ContainsKey("restart") && (Equals(record["restart"], "completed") || Equals(record["restart"], "not_required")) &&
            record.ContainsKey("manual_import_confirmed") && Equals(record["manual_import_confirmed"], false) &&
            record.ContainsKey("verification");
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
        RemoveData(null, roaming, local, false, haveOperationLock);
    }

    internal static void RemoveData(
        string unified,
        string legacyRoaming,
        string legacyLocal,
        bool haveUnifiedLock,
        bool haveLegacyLock)
    {
        var ancestorPins = new List<SafeFileHandle>();
        var rootPins = new List<SafeFileHandle>();
        try
        {
            string pinnedUnified = PinRootForRemoval(unified, ancestorPins, rootPins);
            string pinnedLegacyRoaming = PinRootForRemoval(legacyRoaming, ancestorPins, rootPins);
            string pinnedLegacyLocal = PinRootForRemoval(legacyLocal, ancestorPins, rootPins);
            RemoveDataContents(pinnedUnified, pinnedLegacyRoaming, pinnedLegacyLocal);
            DisposeHandles(rootPins);
            if (!string.IsNullOrEmpty(pinnedUnified) && !haveUnifiedLock) RemoveEmptyFolder(pinnedUnified);
            if (!string.IsNullOrEmpty(pinnedLegacyLocal)) RemoveEmptyFolder(pinnedLegacyLocal);
            if (!string.IsNullOrEmpty(pinnedLegacyRoaming) && !haveLegacyLock) RemoveEmptyFolder(pinnedLegacyRoaming);
        }
        finally
        {
            DisposeHandles(rootPins);
            DisposeHandles(ancestorPins);
        }
    }

    private static void RemoveDataContents(string unified, string legacyRoaming, string legacyLocal)
    {
        if (!string.IsNullOrEmpty(unified))
        {
            RemoveWhitelistedSubdirs(unified);
            RemoveWhitelistedStateFiles(unified);
        }
        if (!string.IsNullOrEmpty(legacyLocal))
        {
            RemoveWhitelistedSubdirs(legacyLocal);
        }
        if (!string.IsNullOrEmpty(legacyRoaming))
        {
            RemoveWhitelistedStateFiles(legacyRoaming);
        }
    }

    private static void RemoveWhitelistedSubdirs(string root)
    {
        foreach (string subdir in WhitelistedSubdirs)
        {
            string path = Path.Combine(root, subdir);
            DeleteDirectoryTreeSafely(path);
        }
    }

    private static void DeleteDirectoryTreeSafely(string directory)
    {
        if (string.IsNullOrEmpty(directory)) return;
        SafeFileHandle pin = TryPinDirectory(directory);
        if (pin == null) return;
        try
        {
            foreach (string item in Directory.EnumerateFileSystemEntries(directory))
            {
                FileAttributes? attributes = Attributes(item);
                if (!attributes.HasValue) continue;
                if ((attributes.Value & FileAttributes.Directory) != 0)
                    DeleteDirectoryTreeSafely(item);
                else
                    File.Delete(item);
            }
        }
        finally
        {
            pin.Dispose();
        }
        // Non-recursive RemoveDirectoryW only removes an empty folder (or a link itself), never a target.
        Directory.Delete(directory, false);
    }

    private static void RemoveWhitelistedStateFiles(string root)
    {
        string settings = Path.Combine(root, SettingsFile);
        if (Attributes(settings).HasValue) File.Delete(settings);
        foreach (string dbFile in StateDbFiles)
        {
            string dbPath = Path.Combine(root, dbFile);
            if (Attributes(dbPath).HasValue) File.Delete(dbPath);
        }
        foreach (string client in Clients)
        {
            string record = Path.Combine(root, client + "-lifecycle.json");
            if (Attributes(record).HasValue) File.Delete(record);
        }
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
        if (string.IsNullOrEmpty(path)) return;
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

    [StructLayout(LayoutKind.Sequential)]
    private struct FileAttributeTag { public uint Attributes; public uint ReparseTag; }

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true, EntryPoint = "CreateFileW")]
    private static extern SafeFileHandle CreateFile(string path, uint access, FileShare share,
        IntPtr security, FileMode creation, uint flags, IntPtr template);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GetFileInformationByHandleEx(SafeFileHandle handle, int informationClass,
        out FileAttributeTag information, uint size);

    [DllImport("advapi32.dll", SetLastError = true, CharSet = CharSet.Unicode, ExactSpelling = true, EntryPoint = "CredDeleteW")]
    private static extern bool CredDelete(string target, uint type, uint flags);

    [DllImport("shell32.dll", CharSet = CharSet.Unicode, EntryPoint = "SHGetFolderPathW")]
    private static extern int SHGetFolderPath(IntPtr window, int folder, IntPtr token, uint flags, StringBuilder path);
}
