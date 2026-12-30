using System.Runtime.InteropServices;

namespace OpenBoard.Core;

/// Explorer can use the shortcut icon instead of WM_SETICON. Keep the default AppUserModelID
/// so the running window still groups with its pin. Only run on an explicit icon change.
public static partial class ShortcutIcons
{
    public static void Refresh(string icon)
    {
        if (!OperatingSystem.IsWindows() || Environment.ProcessPath is not { } exe) return;
        var programs = Environment.GetFolderPath(Environment.SpecialFolder.Programs);
        var roaming = Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData);
        if (programs.Length > 0) Update(Path.Combine(programs, "OpenBoard.lnk"), exe, icon);
        if (roaming.Length == 0) return;
        var pins = Path.Combine(roaming, @"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
        try
        {
            foreach (var path in Directory.EnumerateFiles(pins, "*.lnk"))
                Update(path, exe, icon);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
    }

    private static bool ManagedIcon(string current, string exe, string icon)
    {
        if (current.Length == 0 || current.Equals(exe, StringComparison.OrdinalIgnoreCase)) return true;
        if (!string.Equals(Path.GetDirectoryName(current), Path.GetDirectoryName(icon), StringComparison.OrdinalIgnoreCase))
            return false;
        var name = Path.GetFileName(current);
        return Enum.GetValues<AppIconStyle>().Any(style => Enum.GetValues<AppIconLook>().Any(look =>
            name.Equals(AppIconArt.FileName(style, look), StringComparison.OrdinalIgnoreCase)));
    }

    // IShellLinkW and IPersistFile via their COM slots to support NativeAOT without a runtime wrapper.
    internal static unsafe bool Update(string path, string exe, string icon)
    {
        if (!File.Exists(path)) return false;
        var clsid = new Guid("00021401-0000-0000-C000-000000000046");
        var shellLink = new Guid("000214F9-0000-0000-C000-000000000046");
        var persistFile = new Guid("0000010B-0000-0000-C000-000000000046");
        const uint inProcServer = 1, readWrite = 2, rawPath = 4;
        const int getPath = 3, getIconLocation = 16, setIconLocation = 17, load = 5, save = 6;
        nint link = 0, file = 0;
        try
        {
            if ((File.GetAttributes(path) & (FileAttributes.ReadOnly | FileAttributes.ReparsePoint)) != 0)
                return false;
            if (CoCreateInstance(ref clsid, 0, inProcServer, ref shellLink, out link) != 0 ||
                Marshal.QueryInterface(link, ref persistFile, out file) != 0) return false;
            var shell = *(nint**)link;
            var persist = *(nint**)file;
            fixed (char* name = path, location = icon)
            {
                if (((delegate* unmanaged[Stdcall]<nint, char*, uint, int>)persist[load])(file, name, readWrite) != 0)
                    return false;
                const int capacity = 1024;
                char* buffer = stackalloc char[capacity];
                if (((delegate* unmanaged[Stdcall]<nint, char*, int, nint, uint, int>)shell[getPath])
                    (link, buffer, capacity, 0, rawPath) != 0 ||
                    !exe.Equals(new string(buffer), StringComparison.OrdinalIgnoreCase)) return false;

                int index = 0;
                if (((delegate* unmanaged[Stdcall]<nint, char*, int, int*, int>)shell[getIconLocation])
                    (link, buffer, capacity, &index) != 0 || index != 0) return false;
                var current = new string(buffer);
                if (current.Equals(icon, StringComparison.OrdinalIgnoreCase) || !ManagedIcon(current, exe, icon))
                    return false;
                if (((delegate* unmanaged[Stdcall]<nint, char*, int, int>)shell[setIconLocation])(link, location, 0) != 0 ||
                    ((delegate* unmanaged[Stdcall]<nint, char*, int, int>)persist[save])(file, name, 1) != 0)
                    return false;
                const int updateItem = 0x2000;
                const uint pathW = 5;
                SHChangeNotify(updateItem, pathW, (nint)name, 0);
                return true;
            }
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or COMException) { return false; }
        finally
        {
            if (file != 0) Marshal.Release(file);
            if (link != 0) Marshal.Release(link);
        }
    }

    [LibraryImport("ole32.dll")]
    private static partial int CoCreateInstance(ref Guid clsid, nint outer, uint context, ref Guid iid, out nint result);

    [LibraryImport("shell32.dll")]
    private static partial void SHChangeNotify(int eventId, uint flags, nint item1, nint item2);
}
