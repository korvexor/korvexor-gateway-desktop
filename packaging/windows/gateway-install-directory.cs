using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.AccessControl;
using System.Security.Principal;
using System.Text;
using Microsoft.Deployment.WindowsInstaller;
using FileAttributes = System.IO.FileAttributes;

public static class GatewayInstallDirectory
{
    private const string UnsafePathMessage =
        "Choose a dedicated folder on a local fixed drive under Program Files or another folder protected by Administrators. Setup creates missing folders. Folders writable by ordinary users and directory links are unavailable.";

    private const FileSystemRights ModifyExistingDirectory =
        FileSystemRights.Delete | FileSystemRights.DeleteSubdirectoriesAndFiles |
        FileSystemRights.WriteAttributes | FileSystemRights.WriteExtendedAttributes |
        FileSystemRights.ChangePermissions | FileSystemRights.TakeOwnership;
    private const FileSystemRights ModifyContents =
        ModifyExistingDirectory | FileSystemRights.CreateFiles | FileSystemRights.CreateDirectories;

    [CustomAction]
    public static ActionResult CheckGatewayInstallDirectory(Session session)
    {
        session["GatewayDirectorySafe"] = Check(session) ? "1" : "";
        return ActionResult.Success;
    }

    [CustomAction]
    public static ActionResult ValidateGatewayInstallDirectory(Session session)
    {
        if (Check(session)) return ActionResult.Success;
        using (var error = new Record(0))
        {
            error.FormatString = UnsafePathMessage;
            session.Message(InstallMessage.Error, error);
        }
        return ActionResult.Failure;
    }

    private static bool Check(Session session)
    {
        try
        {
            string registered = session["EXISTING_INSTALLDIR"];
            string directory = session.GetTargetPath("INSTALLDIR");
            return IsSafe(directory, !String.IsNullOrEmpty(registered));
        }
        catch (Exception error)
        {
            session.Log("Gateway Desktop could not validate its installation directory: {0}.", error.GetType().Name);
            return false;
        }
    }

    internal static bool IsSafe(string path, bool upgrade)
    {
        var directory = new DirectoryInfo(Path.GetFullPath(path));
        if (directory.Parent == null || !IsFixedVolume(directory.Root.FullName)) return false;

        // Windows Installer creates any missing directories. Verify the nearest existing
        // ancestor and its inheritable permissions before allowing it to do so.
        DirectoryInfo existing = directory;
        FileAttributes? attributes;
        while (!(attributes = ExistingAttributes(existing.FullName)).HasValue)
        {
            existing = existing.Parent;
            if (existing == null) return false;
        }
        if ((attributes.Value & FileAttributes.Directory) == 0) return false;
        bool creating = existing != directory;
        DirectoryInfo parent = creating ? existing : directory.Parent;
        if (!Protected(parent, ModifyContents, creating)) return false;
        for (DirectoryInfo part = parent.Parent; part != null; part = part.Parent)
        {
            if (!part.Exists || !Protected(part, ModifyExistingDirectory, false)) return false;
        }
        if (creating) return true;
        if (!Protected(directory, ModifyContents, false)) return false;
        if (upgrade) return true;
        using (var entries = directory.EnumerateFileSystemInfos().GetEnumerator()) return !entries.MoveNext();
    }

    private static FileAttributes? ExistingAttributes(string path)
    {
        try { return File.GetAttributes(path); }
        catch (FileNotFoundException) { return null; }
        catch (DirectoryNotFoundException) { return null; }
    }

    private static bool IsFixedVolume(string root)
    {
        if (root.Length != 3 || root[1] != ':' || new DriveInfo(root).DriveType != DriveType.Fixed)
            return false;
        var device = new StringBuilder(1024);
        return QueryDosDevice(root.Substring(0, 2), device, device.Capacity) != 0 &&
            device.ToString().StartsWith(@"\Device\HarddiskVolume", StringComparison.OrdinalIgnoreCase);
    }

    private static bool Protected(DirectoryInfo directory, FileSystemRights denied, bool checkChildInheritance)
    {
        if ((directory.Attributes & FileAttributes.ReparsePoint) != 0) return false;
        DirectorySecurity security = directory.GetAccessControl(AccessControlSections.Owner | AccessControlSections.Access);
        var descriptor = new RawSecurityDescriptor(security.GetSecurityDescriptorBinaryForm(), 0);
        if (!IsTrusted(descriptor.Owner) || descriptor.DiscretionaryAcl == null) return false;

        foreach (GenericAce entry in descriptor.DiscretionaryAcl)
        {
            var rule = entry as QualifiedAce;
            if (rule == null) return false;
            if (rule.AceQualifier == AceQualifier.AccessDenied) continue;
            if (rule.AceQualifier != AceQualifier.AccessAllowed) return false;
            SecurityIdentifier identity = rule.SecurityIdentifier;
            if (IsTrusted(identity)) continue;
            bool inheritOnly = (rule.AceFlags & AceFlags.InheritOnly) != 0;
            // The new directory owner will also be trusted because the parent forbids user creation.
            if (inheritOnly && identity.IsWellKnown(WellKnownSidType.CreatorOwnerSid)) continue;
            if (inheritOnly && !checkChildInheritance) continue;
            // Include raw GENERIC_WRITE and GENERIC_ALL masks in custom Windows ACLs.
            if ((rule.AccessMask & ((int)denied | 0x50000000)) != 0) return false;
        }
        return true;
    }

    private static bool IsTrusted(SecurityIdentifier identity)
    {
        return identity != null &&
            (identity.IsWellKnown(WellKnownSidType.BuiltinAdministratorsSid) ||
             identity.IsWellKnown(WellKnownSidType.LocalSystemSid) ||
             identity.Value == "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464"); // TrustedInstaller
    }

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, ExactSpelling = true, EntryPoint = "QueryDosDeviceW")]
    private static extern uint QueryDosDevice(string name, StringBuilder path, int capacity);
}
