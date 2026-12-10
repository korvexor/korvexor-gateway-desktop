using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Principal;
using System.Text;
using Microsoft.Deployment.WindowsInstaller;
using Microsoft.Win32.SafeHandles;

public static class GatewayInstallDiagnostics
{
    [CustomAction]
    public static ActionResult PreserveGatewayInstallLog(Session session)
    {
        PreserveForSession(session);
        // Diagnostics must never change the installation or rollback result.
        return ActionResult.Success;
    }

    [CustomAction]
    public static ActionResult OpenGatewayInstallLogs(Session session)
    {
        session["GatewayInstallLogsOpened"] = "";
        string saved = PreserveForSession(session);
        if (saved == null) return ActionResult.Success;
        try
        {
            // Invoked only by the explicit Open logs button; never launch on Finish.
            Process.Start(new ProcessStartInfo
            {
                FileName = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows), "explorer.exe"),
                Arguments = "/select,\"" + saved + "\"",
                UseShellExecute = false
            });
            session["GatewayInstallLogsOpened"] = "1";
        }
        catch (Exception error)
        {
            session.Log("Gateway Desktop could not open installation logs: {0}.", error.GetType().Name);
        }
        return ActionResult.Success;
    }

    private static string PreserveForSession(Session session)
    {
        session["GatewayInstallLogPath"] = "";
        try
        {
            if (!IsInvokingUser(session["UserSID"]))
                throw new UnauthorizedAccessException("Installer user identity unavailable");
            using (WindowsIdentity identity = WindowsIdentity.GetCurrent())
            {
                // Resolve the actual invoking token's folder, not environment variables or MSI properties.
                var local = new StringBuilder(260);
                if (SHGetFolderPath(IntPtr.Zero, (int)Environment.SpecialFolder.LocalApplicationData,
                    identity.Token, 0, local) != 0 || local.Length == 0)
                    throw new IOException("User log directory unavailable");
                session.Log("Gateway Desktop is preserving the current installation log snapshot.");
                string saved = Preserve(session["MsiLogFileLocation"], local.ToString());
                session["GatewayInstallLogPath"] = saved;
                return saved;
            }
        }
        catch (Exception error)
        {
            // Do not log arbitrary exception messages, MSI properties, or application credentials.
            session.Log("Gateway Desktop could not preserve installation logs: {0}.", error.GetType().Name);
            return null;
        }
    }

    internal static bool IsInvokingUser(string userSid)
    {
        using (WindowsIdentity identity = WindowsIdentity.GetCurrent())
            return identity.User != null && !identity.IsSystem &&
                !String.IsNullOrEmpty(userSid) && identity.User.Value == userSid;
    }

    internal static string Preserve(string source, string local)
    {
        if (String.IsNullOrEmpty(source) || !Path.IsPathRooted(source) ||
            String.IsNullOrEmpty(local) || !Path.IsPathRooted(local))
            throw new IOException("Installation log path unavailable");
        string folder = Path.Combine(local, "com.korvexor.gateway-desktop", "logs", "install");
        var locks = new List<SafeFileHandle>();
        try
        {
            PinDirectory(new DirectoryInfo(folder), locks);
            string saved = Path.Combine(folder, "install-" + DateTime.UtcNow.ToString("yyyyMMdd-HHmmss") +
                "-" + Guid.NewGuid().ToString("N") + ".log");
            // MSI may still own and write the source, including after a rollback. Open it first,
            // so a missing/unreadable source never produces a misleading empty destination.
            using (var input = new FileStream(source, FileMode.Open, FileAccess.Read,
                FileShare.ReadWrite | FileShare.Delete))
            using (var output = new FileStream(saved, FileMode.CreateNew, FileAccess.Write, FileShare.Read))
            {
                // Snapshot the current length: a concurrently growing log must not keep Finish open.
                long remaining = input.Length;
                byte[] buffer = new byte[65536];
                while (remaining > 0)
                {
                    int read = input.Read(buffer, 0, (int)Math.Min(buffer.Length, remaining));
                    if (read == 0) break;
                    output.Write(buffer, 0, read);
                    remaining -= read;
                }
                output.Flush(true);
            }
            return saved;
        }
        finally
        {
            for (int i = locks.Count - 1; i >= 0; --i) locks[i].Dispose();
        }
    }

    private static void PinDirectory(DirectoryInfo directory, List<SafeFileHandle> locks)
    {
        if (directory.Root.FullName.Length != 3 || new DriveInfo(directory.Root.FullName).DriveType != DriveType.Fixed)
            throw new IOException("A local fixed log directory is required");
        if (directory.Parent != null) PinDirectory(directory.Parent, locks);
        // Parent handles deny FILE_SHARE_DELETE, preventing renames/junction swaps while writing.
        // OPEN_REPARSE_POINT opens the link itself so validation never follows a redirect.
        SafeFileHandle handle = OpenDirectory(directory.FullName);
        if (handle.IsInvalid)
        {
            int error = Marshal.GetLastWin32Error();
            handle.Dispose();
            if (error != 2 && error != 3) throw new IOException("Cannot lock log directory", new Win32Exception(error));
            Directory.CreateDirectory(directory.FullName);
            handle = OpenDirectory(directory.FullName);
        }
        locks.Add(handle);
        FileAttributeTag info;
        if (handle.IsInvalid || !GetFileInformationByHandleEx(handle, 9, out info, 8))
            throw new IOException("Cannot inspect log directory");
        const uint DirectoryAttribute = 0x10, ReparsePointAttribute = 0x400;
        if ((info.Attributes & DirectoryAttribute) == 0 || (info.Attributes & ReparsePointAttribute) != 0)
            throw new IOException("Linked log directories are not allowed");
    }

    private static SafeFileHandle OpenDirectory(string path)
    {
        return CreateFile(path, 0x80, FileShare.ReadWrite, IntPtr.Zero, FileMode.Open,
            0x02000000 | 0x00200000, IntPtr.Zero);
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct FileAttributeTag { public uint Attributes; public uint ReparseTag; }

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern SafeFileHandle CreateFile(string path, uint access, FileShare share,
        IntPtr security, FileMode creation, uint flags, IntPtr template);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GetFileInformationByHandleEx(SafeFileHandle handle, int informationClass,
        out FileAttributeTag information, uint size);

    [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
    private static extern int SHGetFolderPath(IntPtr owner, int folder, IntPtr token, uint flags, StringBuilder path);
}
