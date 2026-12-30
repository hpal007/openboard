using OpenBoard.Core;
using Xunit;

namespace OpenBoard.Core.Tests;

public class MarkdownTests
{
    private static string Shown(string text, MdResult result)
    {
        var hidden = new bool[text.Length];
        foreach (var span in result.Spans.Where(span => span.Style.HasFlag(MdStyle.Hidden)))
        {
            for (var i = span.Start; i < span.Start + span.Length; i++) hidden[i] = true;
        }
        return new string(text.Where((_, index) => !hidden[index]).ToArray());
    }

    [Fact]
    public void HidesMarkersAwayFromTheCaret()
    {
        const string text = "# Title\n**bold** and _it_ and `code` and [link](https://example.com)";
        var unfocused = MarkdownStyler.Style(text, null);
        Assert.Equal("Title\nbold and it and code and link", Shown(text, unfocused));
        Assert.Equal(1, unfocused.Lines[0].HeadingLevel);
        Assert.Contains(unfocused.Spans, span => span.Link == "https://example.com");
        Assert.Contains(unfocused.Spans, span => span.Style.HasFlag(MdStyle.Bold) && text.Substring(span.Start, span.Length) == "bold");

        var editingFirstLine = MarkdownStyler.Style(text, 2);
        Assert.StartsWith("# Title\n", Shown(text, editingFirstLine));
    }

    [Fact]
    public void ListsBecomeSymbols()
    {
        const string text = "- [x] Done\n- [ ] Open\n- Item\n1. One\n> Quote\n---";
        var result = MarkdownStyler.Style(text, null);
        Assert.Equal(MdSymbol.Checked, result.Lines[0].Symbol);
        Assert.Equal(MdSymbol.Unchecked, result.Lines[1].Symbol);
        Assert.Equal(MdSymbol.Bullet, result.Lines[2].Symbol);
        Assert.Equal(MdSymbol.None, result.Lines[3].Symbol);
        Assert.True(result.Lines[3].IsNumbered);
        Assert.True(result.Lines[4].IsQuote);
        Assert.True(result.Lines[5].IsRule);
        Assert.Equal(6, result.Lines[0].HangLength);
        Assert.Equal(6, result.Lines[1].HangLength);
        Assert.Equal(2, result.Lines[2].HangLength);
        Assert.Equal(3, result.Lines[3].HangLength);
        Assert.Equal(2, result.Lines[4].HangLength);
        Assert.Equal(0, result.Lines[5].HangLength);
        Assert.Contains(result.Spans, span => span.Style.HasFlag(MdStyle.Strike) && text.Substring(span.Start, span.Length) == "Done");
        var toggled = MarkdownStyler.ToggleCheck(text, result.Lines[1].Start, result.Lines[1].CheckIndex);
        Assert.StartsWith("- [x] Done\n- [x] Open", toggled);
    }

    [Fact]
    public void FencedCodeIsOneBlockWithColors()
    {
        var result = MarkdownStyler.Style(SeedData.AboutNotes, null);
        var block = result.Lines.Where(line => line.CodeBlock == 1).ToList();
        Assert.Equal(6, block.Count);
        Assert.Equal("yaml", block[0].Language);
        Assert.StartsWith("name: Release", result.CodeBlocks[1]);
        var keyLine = block[1];
        Assert.Contains(result.Spans, span => span.Color == MdColor.Teal && span.Start == keyLine.Start);
        Assert.Contains(result.Spans, span => span.Color == MdColor.Secondary && SeedData.AboutNotes.Substring(span.Start, span.Length) == "# every version tag");
    }

    [Fact]
    public void HighlighterKnowsKeywordsStringsAndComments()
    {
        var colors = SyntaxHighlighter.Colors("let x = \"a // b\" // note", "rust");
        Assert.Contains(colors, run => run.Offset == 0 && run.Color == MdColor.Pink);
        Assert.Contains(colors, run => run.Color == MdColor.Red && run.Length == 8);
        Assert.Contains(colors, run => run.Color == MdColor.Secondary && run.Offset == 17);
        Assert.Contains(SyntaxHighlighter.Colors("SELECT * from t", "sql"), run => run.Offset == 0 && run.Color == MdColor.Pink);
        Assert.Contains(SyntaxHighlighter.Colors("<div class=\"a\">", "html"), run => run.Color == MdColor.Orange);
    }

    [Fact]
    public void WrapsTheSelection()
    {
        var (text, start, length) = MarkdownStyler.Wrap("make bold", 5, 4, "**");
        Assert.Equal("make **bold**", text);
        Assert.Equal((7, 4), (start, length));
    }

    [Fact]
    public void NotesKeepListsEmphasisLinksAndImages()
    {
        const string text = "# Testing\n\nSome items:\n- [x] sad\n\n- asd\n1. first\n**bold** and *italic*\n[site](https://example.com) and https://example.com/docs\n![shot](attachments/shot.png)";
        var result = MarkdownStyler.Style(text, null);
        Assert.Equal(1, result.Lines[0].HeadingLevel);
        Assert.Equal(MdSymbol.Checked, result.Lines[3].Symbol);
        Assert.Equal(MdSymbol.Bullet, result.Lines[5].Symbol);
        Assert.True(result.Lines[6].IsNumbered);
        Assert.Contains(result.Spans, span => span.Style.HasFlag(MdStyle.Bold) && text.Substring(span.Start, span.Length) == "bold");
        Assert.Contains(result.Spans, span => span.Style.HasFlag(MdStyle.Italic) && text.Substring(span.Start, span.Length) == "italic");
        Assert.Contains(result.Spans, span => span.Link == "https://example.com");
        Assert.Contains(result.Spans, span => span.Link == "https://example.com/docs");
        Assert.Equal("attachments/shot.png", result.Lines[^1].ImageSource);
        Assert.Equal("shot", result.Lines[^1].ImageAlt);
        const string mixed = "- [ ] see ![shot](attachments/shot.png) later\n`![no](attachments/no.png)`";
        var mixedResult = MarkdownStyler.Style(mixed, null);
        Assert.Equal(MdSymbol.Unchecked, mixedResult.Lines[0].Symbol);
        Assert.Null(mixedResult.Lines[0].ImageSource);
        var mixedImages = MarkdownStyler.Images(mixed, mixedResult.Lines[0].Start, mixedResult.Lines[0].Start + mixedResult.Lines[0].Length);
        Assert.Equal(("shot", "attachments/shot.png"), (mixedImages[0].Alt, mixedImages[0].Source));
        Assert.Empty(MarkdownStyler.Images(mixed, mixedResult.Lines[1].Start, mixedResult.Lines[1].Start + mixedResult.Lines[1].Length));
        const string boxed = "- [x] ![shot](attachments/shot.png)";
        var boxedResult = MarkdownStyler.Style(boxed, null);
        Assert.Equal(MdSymbol.Checked, boxedResult.Lines[0].Symbol);
        Assert.Equal("attachments/shot.png", boxedResult.Lines[0].ImageSource);
        Assert.Equal("## Title", MarkdownStyler.SetHeading("# Title", 2));
        Assert.Equal("Title", MarkdownStyler.SetHeading("## Title", 0));
        Assert.Equal("- item", MarkdownStyler.SetList("1. item", "- "));
        Assert.Equal("1. item", MarkdownStyler.SetList("- item", "1. "));
        Assert.Equal("[OpenBoard](https://example.com)", MarkdownStyler.LinkMarkup("OpenBoard", "https://example.com"));
        Assert.Equal("![shot](attachments/shot.png)", MarkdownStyler.ImageMarkup("shot", "attachments/shot.png"));
    }
}

public class BasicsTests
{
    [Fact]
    public void UrgentBadgeTurnsGrayWhenDone()
    {
        Assert.Equal(Palette.Hex("red"), Priority.Urgent.UrgentBadgeHex(false));
        Assert.Equal(Palette.Hex("gray"), Priority.Urgent.UrgentBadgeHex(true));
        Assert.Equal(Palette.Hex("red"), Priority.High.UrgentBadgeHex(true));
        Assert.Equal(Palette.Hex("red"), Priority.None.UrgentBadgeHex(true));
        Assert.Equal(Palette.Hex("red"), Priority.Urgent.Color());
    }

    [Fact]
    public void DayLabels()
    {
        try
        {
            Day.Now = () => new DateTime(2026, 6, 15, 10, 0, 0);
            Assert.Equal("Today", Day.Label("2026-06-15"));
            Assert.Equal("Tomorrow", Day.Label("2026-06-16"));
            Assert.Equal("Yesterday", Day.Label("2026-06-14"));
            Assert.True(Day.IsOverdue("2026-06-01"));
            Assert.Equal("2 work items", Day.Counted(2, "work item"));
            var todayOffset = Day.TodayOffset();
            Assert.Equal(new DateTime(2026, 6, 15, 0, 0, 0), todayOffset.DateTime);
            Assert.Equal(Day.Today, Day.String(todayOffset.DateTime));
        }
        finally
        {
            Day.Now = () => DateTime.Now;
        }
    }

    [Fact]
    public void OutsideClickDismissalDefaultsOnPersistsAndIsSearchable()
    {
        var folder = Directory.CreateTempSubdirectory("openboard-settings-");
        var path = Path.Combine(folder.FullName, "settings.json");
        try
        {
            var settings = AppSettings.Load(path);
            Assert.True(settings.Bool(SettingKey.DismissDialogsOnOutsideClick));
            settings.Set(SettingKey.DismissDialogsOnOutsideClick, false);
            Assert.False(AppSettings.Load(path).Bool(SettingKey.DismissDialogsOnOutsideClick));
            foreach (var query in new[] { "outside", "dialog", "backdrop" })
            {
                var match = SettingEntry.Matching(query).First();
                Assert.Equal(SettingKey.DismissDialogsOnOutsideClick, match.Id);
                Assert.Equal(SettingsTab.General, match.Pane);
            }
        }
        finally
        {
            folder.Delete(true);
        }
    }

    [Fact]
    public void SettingsKeepMacRawValues()
    {
        var folder = Path.Combine(Path.GetTempPath(), "openboard-settings-" + Guid.NewGuid().ToString("N"));
        var path = Path.Combine(folder, "settings.json");
        try
        {
            var settings = AppSettings.Load(path);
            Assert.Equal(WorkLayout.Kanban, settings.Choice(SettingKey.WorkLayout, WorkLayout.List));
            settings.Set(SettingKey.LaunchPage, LaunchPage.LastProject);
            settings.Set(SettingKey.SidebarWidth, 280.0);
            Assert.Contains("\"lastProject\"", File.ReadAllText(path));
            var again = AppSettings.Load(path);
            Assert.Equal(280, again.Double(SettingKey.SidebarWidth));
            var test = AppSettings.ForTest(path, "workLayout=list,confirmDeletes=false,sidebarWidth=300");
            Assert.Equal(WorkLayout.List, test.Choice(SettingKey.WorkLayout, WorkLayout.Kanban));
            Assert.False(test.Bool(SettingKey.ConfirmDeletes));
            Assert.Equal(300, test.Double(SettingKey.SidebarWidth));
        }
        finally
        {
            if (Directory.Exists(folder)) Directory.Delete(folder, true);
        }
    }

    [Fact]
    public void BoardPrefsStayIndependentPerProject()
    {
        var folder = Path.Combine(Path.GetTempPath(), "openboard-board-prefs-" + Guid.NewGuid().ToString("N"));
        var path = Path.Combine(folder, "settings.json");
        try
        {
            var settings = AppSettings.Load(path);
            settings.Set(SettingKey.Appearance, AppAppearance.Dark);
            settings.UseBoardProject("school");
            settings.Set(SettingKey.WorkLayout, WorkLayout.List);
            settings.Set(SettingKey.ShowBacklogColumn, false);
            settings.Set(SettingKey.Density, CardDensity.Compact);
            settings.UseBoardProject("main");
            Assert.Equal(WorkLayout.Kanban, settings.Choice(SettingKey.WorkLayout, WorkLayout.List));
            Assert.True(settings.Bool(SettingKey.ShowBacklogColumn));
            Assert.Equal(CardDensity.Comfortable, settings.Choice(SettingKey.Density, CardDensity.Compact));
            settings.Set(SettingKey.WorkLayout, WorkLayout.Kanban);
            settings.Set(SettingKey.ShowBacklogColumn, true);

            var again = AppSettings.Load(path);
            Assert.Equal(AppAppearance.Dark, again.Choice(SettingKey.Appearance, AppAppearance.System));
            again.UseBoardProject("school");
            Assert.Equal(WorkLayout.List, again.Choice(SettingKey.WorkLayout, WorkLayout.Kanban));
            Assert.False(again.Bool(SettingKey.ShowBacklogColumn));
            Assert.Equal(CardDensity.Compact, again.Choice(SettingKey.Density, CardDensity.Comfortable));
            again.UseBoardProject("main");
            Assert.Equal(WorkLayout.Kanban, again.Choice(SettingKey.WorkLayout, WorkLayout.List));
            Assert.True(again.Bool(SettingKey.ShowBacklogColumn));
            Assert.Contains("\"boardPrefs\"", File.ReadAllText(path));
        }
        finally
        {
            if (Directory.Exists(folder)) Directory.Delete(folder, true);
        }
    }

    [Fact]
    public void NewProjectsInheritPreviousGlobalBoardPrefs()
    {
        var settings = AppSettings.InMemory();
        settings.Set(SettingKey.WorkLayout, WorkLayout.List);
        settings.Set(SettingKey.ShowBacklogColumn, false);
        settings.UseBoardProject("school");
        Assert.Equal(WorkLayout.List, settings.Choice(SettingKey.WorkLayout, WorkLayout.Kanban));
        Assert.False(settings.Bool(SettingKey.ShowBacklogColumn));
        settings.Set(SettingKey.WorkLayout, WorkLayout.Kanban);
        settings.UseBoardProject("main");
        Assert.Equal(WorkLayout.List, settings.Choice(SettingKey.WorkLayout, WorkLayout.Kanban));
        Assert.False(settings.Bool(SettingKey.ShowBacklogColumn));
        settings.UseBoardProject("school");
        Assert.Equal(WorkLayout.Kanban, settings.Choice(SettingKey.WorkLayout, WorkLayout.List));
    }

    [Fact]
    public void DoneDisplayDefaultsToExpandedAndStaysPerProject()
    {
        var settings = AppSettings.InMemory();
        Assert.Equal(DoneDisplay.Expanded, settings.Choice(SettingKey.DoneDisplay, DoneDisplay.Hidden));
        Assert.True(BoardSettings.IsKey(SettingKey.DoneDisplay));

        settings.UseBoardProject("obd");
        settings.Set(SettingKey.DoneDisplay, DoneDisplay.Collapsed);
        Assert.Equal(DoneDisplay.Collapsed, settings.Choice(SettingKey.DoneDisplay, DoneDisplay.Expanded));

        settings.UseBoardProject("other");
        Assert.Equal(DoneDisplay.Expanded, settings.Choice(SettingKey.DoneDisplay, DoneDisplay.Collapsed));
        settings.Set(SettingKey.DoneDisplay, DoneDisplay.Hidden);
        Assert.Equal(DoneDisplay.Hidden, settings.Choice(SettingKey.DoneDisplay, DoneDisplay.Expanded));

        settings.UseBoardProject("obd");
        Assert.Equal(DoneDisplay.Collapsed, settings.Choice(SettingKey.DoneDisplay, DoneDisplay.Expanded));

        Assert.Contains(SettingEntry.Matching("collapse"), entry => entry.Id == SettingKey.DoneDisplay);
        Assert.Contains(SettingEntry.Matching("settled"), entry => entry.Id == SettingKey.DoneDisplay);
    }

    [Fact]
    public void IconsMapToFluentGlyphs()
    {
        Assert.Equal(ProjectIcons.Glyph("globe"), ProjectIcons.Glyph("globe.fill"));
        Assert.Equal(ProjectIcons.FolderGlyph, ProjectIcons.Glyph("no.such.symbol"));
        Assert.All(ProjectIcons.All, icon => Assert.NotEqual("", ProjectIcons.Glyph(icon)));
        Assert.True(ProjectIcons.IsEmoji("🚀"));
        Assert.False(ProjectIcons.IsEmoji("star.fill"));
        Assert.Contains("🚀", EmojiCatalog.Search("rocket"));
        Assert.Equal(8, EmojiCatalog.Categories.Count);
    }

    [Fact]
    public void ThemesBlend()
    {
        var project = new Project { Color = "blue", ThemeColors = new() { "#6E5BF0", "#C45BD8" }, ThemeIntensity = 50 };
        var theme = SpaceTheme.Of(project);
        Assert.True(theme.Stops.Length >= 2);
        Assert.Equal("#000000", Hsb.Mix("#000000", "#FFFFFF", 0).ToUpperInvariant());
    }
}

public class AppIconTests
{
    private static string Repository()
    {
        var folder = new DirectoryInfo(AppContext.BaseDirectory);
        while (folder is not null && !Directory.Exists(Path.Combine(folder.FullName, "windows", "src"))) folder = folder.Parent;
        return folder?.FullName ?? throw new DirectoryNotFoundException("repository root");
    }

    private static Dictionary<int, byte[]> Images(byte[] ico)
    {
        var images = new Dictionary<int, byte[]>();
        int count = BitConverter.ToUInt16(ico, 4);
        for (var index = 0; index < count; index++)
        {
            var entry = 6 + 16 * index;
            var length = BitConverter.ToInt32(ico, entry + 8);
            var offset = BitConverter.ToInt32(ico, entry + 12);
            var png = ico.AsSpan(offset, length).ToArray();
            var size = (png[16] << 24) | (png[17] << 16) | (png[18] << 8) | png[19];
            using var data = new MemoryStream();
            for (var at = 8; at < png.Length;)
            {
                var chunk = (png[at] << 24) | (png[at + 1] << 16) | (png[at + 2] << 8) | png[at + 3];
                if (System.Text.Encoding.ASCII.GetString(png, at + 4, 4) == "IDAT") data.Write(png, at + 8, chunk);
                at += 12 + chunk;
            }
            data.Position = 0;
            using var inflated = new MemoryStream();
            using (var zlib = new System.IO.Compression.ZLibStream(data, System.IO.Compression.CompressionMode.Decompress)) zlib.CopyTo(inflated);
            var raw = inflated.ToArray();
            var pixels = new byte[size * size * 4];
            for (var row = 0; row < size; row++)
            {
                Assert.Equal(0, raw[row * (size * 4 + 1)]);
                Array.Copy(raw, row * (size * 4 + 1) + 1, pixels, row * size * 4, size * 4);
            }
            images[size] = pixels;
        }
        return images;
    }

    [Fact]
    public void TheExecutableIconIsTheDefaultDrawnIcon()
    {
        var committed = Images(File.ReadAllBytes(Path.Combine(Repository(), "windows", "src", "OpenBoard.App", "Assets", "OpenBoard.ico")));
        var drawn = Images(AppIconArt.Ico(AppIconStyle.Columns, AppIconLook.Light));
        Assert.Equal(drawn.Keys.Order(), committed.Keys.Order());
        foreach (var (size, pixels) in drawn)
        {
            var differences = pixels.Zip(committed[size]).Count(pair => Math.Abs(pair.First - pair.Second) > 2);
            Assert.True(differences == 0, $"{differences} channel values differ at {size} px");
        }
    }

    [Fact]
    public void EveryStyleDrawsInBothLooks()
    {
        foreach (var style in Enum.GetValues<AppIconStyle>())
        {
            var light = AppIconArt.Render(style, AppIconLook.Light, 64);
            var dark = AppIconArt.Render(style, AppIconLook.Dark, 64);
            Assert.Equal(64 * 64 * 4, light.Length);
            Assert.NotEqual(light, dark);
            Assert.Contains(light.Where((_, index) => index % 4 == 3), alpha => alpha == 255);
            Assert.Equal(0, light[3]);
        }
    }

    [Fact]
    public void IconFilesAreDistinctPerStyleAndLook()
    {
        var files = new HashSet<string>();
        foreach (var style in Enum.GetValues<AppIconStyle>())
        {
            foreach (var look in Enum.GetValues<AppIconLook>())
            {
                var file = AppIconArt.FileName(style, look);
                Assert.EndsWith(".ico", file);
                Assert.True(files.Add(file), $"Duplicate icon file name: {file}");
            }
        }
    }

    [Fact]
    public async Task ConcurrentIconWritesSucceedWithoutLeavingTempFiles()
    {
        var folder = Directory.CreateTempSubdirectory("openboard-icons-");
        try
        {
            var tasks = Enumerable.Range(0, 8)
                .Select(_ => Task.Run(() => AppIconArt.EnsureIconFile(folder.FullName, AppIconStyle.Columns, AppIconLook.Dark)))
                .ToArray();
            var paths = await Task.WhenAll(tasks);
            var expected = Path.Combine(folder.FullName, AppIconArt.FileName(AppIconStyle.Columns, AppIconLook.Dark));
            Assert.All(paths, path => Assert.Equal(expected, path));
            var bytes = File.ReadAllBytes(expected);
            Assert.True(bytes.Length > 6);
            Assert.Equal((byte)0, bytes[0]);
            Assert.Equal((byte)0, bytes[1]);
            Assert.Equal((byte)1, bytes[2]);
            Assert.Equal((byte)0, bytes[3]);
            Assert.Empty(Directory.GetFiles(folder.FullName, "*.tmp"));
        }
        finally
        {
            folder.Delete(true);
        }
    }

    [Fact]
    public void SettingsCatalogMatchesTitlesSectionsAndKeywords()
    {
        Assert.Empty(SettingEntry.Matching("   "));
        var backups = SettingEntry.Matching("backup");
        Assert.Contains(backups, entry => entry.Id == SettingKey.AutomaticBackups && entry.Pane == SettingsTab.Data);
        Assert.Contains(backups, entry => entry.Id == SettingKey.LastBackupAt);

        var titleFirst = SettingEntry.Matching("accent");
        Assert.Equal(SettingKey.Accent, titleFirst[0].Id);

        var byKeyword = SettingEntry.Matching("sqlite");
        Assert.Contains(byKeyword, entry => entry.Id == SettingEntry.DataFile.Id);

        var multiWord = SettingEntry.Matching("page corner");
        Assert.Single(multiWord);
        Assert.Equal(SettingKey.PageCornerRadius, multiWord[0].Id);
        Assert.Equal("Appearance › Page frame", multiWord[0].Location);

        var mcp = SettingEntry.Matching("wsl");
        Assert.Contains(mcp, entry => entry.Id == SettingEntry.CopyMcpCommand.Id);

        Assert.Equal(SettingEntry.All.Count, SettingEntry.All.Select(entry => entry.Id).Distinct().Count());
    }

    [Fact]
    public void BuildsWindowsAndWslMcpCommands()
    {
        Assert.Equal("/mnt/c/Users/Omar/OpenBoard/bin/openboard.exe",
            McpCommand.WslPath(@"C:\Users\Omar\OpenBoard\bin\openboard.exe"));
        Assert.Equal("/mnt/d/tools/openboard.exe",
            McpCommand.WslPath(@"D:\tools\openboard.exe"));
        Assert.Equal("claude mcp add openboard -- \"C:\\Users\\Omar\\OpenBoard\\bin\\openboard.exe\" mcp",
            McpCommand.Windows(@"C:\Users\Omar\OpenBoard\bin\openboard.exe"));
        Assert.Equal("claude mcp add openboard -- /mnt/c/Users/Omar/OpenBoard/bin/openboard.exe mcp",
            McpCommand.Wsl(@"C:\Users\Omar\OpenBoard\bin\openboard.exe"));
        Assert.Equal("claude mcp add openboard -- \"/mnt/c/Program Files/OpenBoard/bin/openboard.exe\" mcp",
            McpCommand.Wsl(@"C:\Program Files\OpenBoard\bin\openboard.exe"));
    }
}

public class IconSearchTests
{
    [Fact]
    public void MatchesWordsBeforeCollapsingSharedGlyphs()
    {
        Assert.Contains("globe.americas.fill", ProjectIcons.Search("AMERICAS globe"));
        Assert.Empty(ProjectIcons.Search("missing-symbol-name"));
        var icons = ProjectIcons.Search(" ").ToList();
        Assert.Equal(icons.Count, icons.Select(n => ProjectIcons.VectorPath(n) ?? ProjectIcons.Glyph(n)).Distinct().Count());
    }
}
