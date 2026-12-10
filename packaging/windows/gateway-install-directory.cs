using System;
using System.IO;
using Microsoft.Deployment.WindowsInstaller;
using FileAttributes = System.IO.FileAttributes;

public static class GatewayInstallDirectory
{
    private const string InvalidPathMessage =
        "Choose an application folder on a local fixed drive. Setup creates missing folders automatically. A file or directory link cannot be used as an installation folder.";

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
        var directory = new DirectoryInfo(Path.GetFullPath(path));
        if (directory.Parent == null || directory.Root.FullName.Length != 3 ||
            new DriveInfo(directory.Root.FullName).DriveType != DriveType.Fixed)
            return false;

        // MSI creates missing parents and the application directory during its transaction.
        // Existing directories can contain unrelated files or leftovers from an uninstall.
        for (DirectoryInfo part = directory; part != null; part = part.Parent)
        {
            FileAttributes? attributes = ExistingAttributes(part.FullName);
            if (attributes.HasValue &&
                ((attributes.Value & FileAttributes.Directory) == 0 ||
                 (attributes.Value & FileAttributes.ReparsePoint) != 0))
                return false;
        }
        return true;
    }

    private static FileAttributes? ExistingAttributes(string path)
    {
        try { return File.GetAttributes(path); }
        catch (FileNotFoundException) { return null; }
        catch (DirectoryNotFoundException) { return null; }
    }
}
