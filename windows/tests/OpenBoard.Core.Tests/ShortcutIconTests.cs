using Xunit;

namespace OpenBoard.Core.Tests;

public class ShortcutIconTests
{
    [Fact]
    public void OnlyUpdatesMatchingDefaultOrPreviouslyGeneratedShortcutIcons()
    {
        if (!OperatingSystem.IsWindows()) return;
        var folder = Directory.CreateTempSubdirectory("OpenBoard icons ");
        try
        {
            var exe = Environment.ProcessPath!;
            var path = Path.Combine(folder.FullName, "OpenBoard.lnk");
            var first = AppIconArt.EnsureIconFile(folder.FullName, AppIconStyle.Stack, AppIconLook.Light);
            var second = AppIconArt.EnsureIconFile(folder.FullName, AppIconStyle.Roadmap, AppIconLook.Dark);
            dynamic shell = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell", true)!)!;
            dynamic shortcut = shell.CreateShortcut(path);
            shortcut.TargetPath = exe;
            shortcut.Arguments = "--preserve";
            shortcut.Save();
            Assert.True(ShortcutIcons.Update(path, exe, first));
            shortcut.IconLocation = exe + ",0";
            shortcut.Save();

            Assert.False(ShortcutIcons.Update(path, exe + ".other", first));
            Assert.True(ShortcutIcons.Update(path, exe, first));
            Assert.False(ShortcutIcons.Update(path, exe, first));
            Assert.True(ShortcutIcons.Update(path, exe, second));
            shortcut = shell.CreateShortcut(path);
            Assert.StartsWith(second, (string)shortcut.IconLocation, StringComparison.OrdinalIgnoreCase);
            Assert.Equal("--preserve", (string)shortcut.Arguments);
            shortcut.IconLocation = Path.Combine(folder.FullName, "custom.ico") + ",0";
            shortcut.Save();
            Assert.False(ShortcutIcons.Update(path, exe, first));
        }
        finally { folder.Delete(true); }
    }
}
