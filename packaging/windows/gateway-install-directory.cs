using System;
using System.IO;
using System.Security.AccessControl;
using System.Security.Principal;
using Microsoft.Deployment.WindowsInstaller;
using FileAttributes = System.IO.FileAttributes;

public static class GatewayInstallDirectory
{
    private const string InvalidPathMessage =
        "Choose an administrator-protected application folder on a local fixed drive (for example, under Program Files). User-writable folders, drive roots, files, and directory links cannot be used as an installation folder.";

    private static readonly SecurityIdentifier LocalSystemSid =
        new SecurityIdentifier(WellKnownSidType.LocalSystemSid, null);
    private static readonly SecurityIdentifier BuiltinAdminsSid =
        new SecurityIdentifier(WellKnownSidType.BuiltinAdministratorsSid, null);
    private static readonly SecurityIdentifier CreatorOwnerSid =
        new SecurityIdentifier(WellKnownSidType.CreatorOwnerSid, null);
    private static readonly SecurityIdentifier TrustedInstallerSid =
        new SecurityIdentifier("S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464");

    // Specific + generic write/create/delete/ACL/ownership bits.
    private const uint DangerousWriteRightsMask =
        0x00000002u | // FILE_WRITE_DATA / FILE_ADD_FILE
        0x00000004u | // FILE_APPEND_DATA / FILE_ADD_SUBDIRECTORY
        0x00000010u | // FILE_WRITE_EA
        0x00000040u | // FILE_DELETE_CHILD
        0x00000100u | // FILE_WRITE_ATTRIBUTES
        0x00010000u | // DELETE
        0x00040000u | // WRITE_DAC
        0x00080000u | // WRITE_OWNER
        0x10000000u | // GENERIC_ALL
        0x40000000u;  // GENERIC_WRITE

    private static readonly string[] ManagedSubdirs = { "resources", "docs", "support" };

    [CustomAction]
    public static ActionResult CheckGatewayInstallDirectory(Session session)
    {
        session["GatewayDirectorySafe"] = Check(session) ? "1" : "";
        return ActionResult.Success;
    }

    [CustomAction]
    public static ActionResult ValidateGatewayInstallDirectory(Session session)
    {
        // Deferred actions receive only the frozen install path, without MSI directory APIs.
        if (Check(session, true)) return ActionResult.Success;
        using (var error = new Record(0))
        {
            error.FormatString = InvalidPathMessage;
            session.Message(InstallMessage.Error, error);
        }
        return ActionResult.Failure;
    }

    private static bool Check(Session session, bool deferred = false)
    {
        try { return IsSafe(deferred ? session["CustomActionData"] : session.GetTargetPath("INSTALLDIR")); }
        catch (Exception error)
        {
            session.Log("Gateway Desktop could not validate its installation directory: {0}.", error.GetType().Name);
            return false;
        }
    }

    internal static bool IsSafe(string path)
    {
        if (string.IsNullOrWhiteSpace(path)) return false;
        var directory = new DirectoryInfo(Path.GetFullPath(path));
        if (directory.Parent == null || directory.Root.FullName.Length != 3 ||
            new DriveInfo(directory.Root.FullName).DriveType != DriveType.Fixed)
            return false;

        DirectoryInfo nearestExisting = null;
        // Validate every existing ancestor is a non-reparse directory and locate the nearest existing parent.
        for (DirectoryInfo part = directory; part != null; part = part.Parent)
        {
            FileAttributes? attributes = ExistingAttributes(part.FullName);
            if (!attributes.HasValue) continue;
            if ((attributes.Value & FileAttributes.Directory) == 0 ||
                (attributes.Value & FileAttributes.ReparsePoint) != 0)
                return false;
            if (nearestExisting == null)
                nearestExisting = part;
        }

        // Reject bare drive roots (e.g. C:\Korvexor or D:\Korvexor) and non-admin-protected parents.
        if (nearestExisting == null || nearestExisting.Parent == null)
            return false;
        if (!IsAdminProtected(nearestExisting.FullName))
            return false;

        // On repair/upgrade where INSTALLDIR already exists, also verify managed subdirectories.
        if (ExistingAttributes(directory.FullName).HasValue)
        {
            foreach (string subdir in ManagedSubdirs)
            {
                string subPath = Path.Combine(directory.FullName, subdir);
                FileAttributes? subAttr = ExistingAttributes(subPath);
                if (!subAttr.HasValue) continue;
                if ((subAttr.Value & FileAttributes.Directory) == 0 ||
                    (subAttr.Value & FileAttributes.ReparsePoint) != 0 ||
                    !IsAdminProtected(subPath))
                    return false;
            }
        }
        return true;
    }

    internal static bool IsAdminProtected(string directoryPath)
    {
        try
        {
            DirectorySecurity security = Directory.GetAccessControl(directoryPath);
            var owner = security.GetOwner(typeof(SecurityIdentifier)) as SecurityIdentifier;
            if (owner == null || !IsPrivilegedSid(owner))
                return false;

            AuthorizationRuleCollection rules = security.GetAccessRules(true, true, typeof(SecurityIdentifier));
            foreach (AuthorizationRule raw in rules)
            {
                var rule = raw as FileSystemAccessRule;
                if (rule == null || rule.AccessControlType != AccessControlType.Allow)
                    continue;
                uint rights = unchecked((uint)(int)rule.FileSystemRights);
                if ((rights & DangerousWriteRightsMask) == 0)
                    continue;

                var sid = rule.IdentityReference as SecurityIdentifier;
                if (sid == null) return false;
                if (IsPrivilegedSid(sid)) continue;
                if (sid.Equals(CreatorOwnerSid) &&
                    (rule.PropagationFlags & PropagationFlags.InheritOnly) != 0)
                    continue;
                return false;
            }
            return true;
        }
        catch
        {
            return false;
        }
    }

    private static bool IsPrivilegedSid(SecurityIdentifier sid)
    {
        return sid.Equals(LocalSystemSid) ||
               sid.Equals(BuiltinAdminsSid) ||
               sid.Equals(TrustedInstallerSid);
    }

    private static FileAttributes? ExistingAttributes(string path)
    {
        try { return File.GetAttributes(path); }
        catch (FileNotFoundException) { return null; }
        catch (DirectoryNotFoundException) { return null; }
    }
}
