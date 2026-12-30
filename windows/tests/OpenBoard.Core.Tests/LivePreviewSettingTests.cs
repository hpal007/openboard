using OpenBoard.Core;
using Xunit;

namespace OpenBoard.Core.Tests;

public class LivePreviewSettingTests
{
    [Fact]
    public void LivePreviewIsOffUntilChosenAndThenRemembered()
    {
        var folder = Directory.CreateTempSubdirectory("openboard-live-");
        try
        {
            var path = Path.Combine(folder.FullName, "settings.json");
            var settings = AppSettings.Load(path);
            var changedKeys = new List<string>();
            settings.Changed += key => changedKeys.Add(key);

            Assert.False(settings.Bool(SettingKey.LiveNotesPreview));
            settings.Set(SettingKey.LiveNotesPreview, true);
            Assert.Contains(SettingKey.LiveNotesPreview, changedKeys);
            Assert.True(AppSettings.Load(path).Bool(SettingKey.LiveNotesPreview));
        }
        finally
        {
            folder.Delete(true);
        }
    }

    [Fact]
    public void ToggleCheckOnlyMutatesActualCheckboxesAndRejectsStaleOffsets()
    {
        var md = "- [ ] First\n- [x] Second\n- [X] Third";
        Assert.Equal("- [x] First\n- [x] Second\n- [X] Third", MarkdownStyler.ToggleCheck(md, 0, 3));
        Assert.Equal("- [ ] First\n- [ ] Second\n- [X] Third", MarkdownStyler.ToggleCheck(md, 12, 3));
        Assert.Equal("- [ ] First\n- [x] Second\n- [ ] Third", MarkdownStyler.ToggleCheck(md, 25, 3));

        // Stale/shifted offsets after text changed must leave unrelated text untouched.
        var edited = "Plain paragraph without checkboxes";
        Assert.Equal(edited, MarkdownStyler.ToggleCheck(edited, 0, 3));
        Assert.Equal(edited, MarkdownStyler.ToggleCheck(edited, 0, 0));
        Assert.Equal(edited, MarkdownStyler.ToggleCheck(edited, 0, edited.Length - 1));
        Assert.Equal("[a] not a check", MarkdownStyler.ToggleCheck("[a] not a check", 0, 1));
    }
}
