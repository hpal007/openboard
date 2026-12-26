using System.Globalization;
using System.Text;

namespace OpenBoard.Core;

public sealed record SettingEntry(string Id, SettingsTab Pane, string Title, string? Section = null, string Keywords = "")
{
    public const string AgentsSection = "Agents";
    public const string PageFrameSection = "Page frame";
    public const string ShowOnCardsSection = "Show on cards";
    public const string LanesSection = "Lanes";
    public const string BackupsSection = "Backups";
    public const string MoveDataSection = "Move your data";
    public const string AppIconSection = "App icon";

    public bool IsPane => Id == PaneId(Pane);

    public string Location => Section is null ? Pane.ToString() : $"{Pane} › {Section}";

    public static string PaneId(SettingsTab pane) => $"pane-{AppSettings.RawValue(pane)}";

    public static string PaneGlyph(SettingsTab pane) => pane switch
    {
        SettingsTab.General => "\uE713",
        SettingsTab.Appearance => "\uE790",
        SettingsTab.Sidebar => "\uE89F",
        SettingsTab.Board => "\uE8A1",
        SettingsTab.Data => "\uE8B7",
        _ => "\uE91B",
    };

    private static string Options<T>(Func<T, string> title) where T : struct, Enum =>
        string.Join(' ', Enum.GetValues<T>().Select(title));

    public static readonly SettingEntry LaunchPage = new(
        SettingKey.LaunchPage, SettingsTab.General, "Open at launch",
        Keywords: "start startup open " + Options<OpenBoard.Core.LaunchPage>(v => v.Title()));
    public static readonly SettingEntry NewTaskPosition = new(
        SettingKey.NewTaskPosition, SettingsTab.General, "Add new tasks to the",
        Keywords: "new work item task position order " + Options<OpenBoard.Core.NewTaskPosition>(v => v.Title()));
    public static readonly SettingEntry ConfirmDeletes = new(
        SettingKey.ConfirmDeletes, SettingsTab.General, "Ask before deleting tasks",
        Keywords: "confirm delete warning alert");
    public static readonly SettingEntry CommandPath = new(
        "commandPath", SettingsTab.General, "Add openboard to PATH", AgentsSection,
        Keywords: "cli command terminal mcp agent path");
    public static readonly SettingEntry CopyMcpCommand = new(
        "copyMcpCommand", SettingsTab.General, "Copy MCP command", AgentsSection,
        Keywords: "claude code mcp server agent wsl windows clipboard connect");

    public static readonly SettingEntry Appearance = new(
        SettingKey.Appearance, SettingsTab.Appearance, "App theme",
        Keywords: "appearance mode dark light night system " + Options<AppAppearance>(v => v.Title()));
    public static readonly SettingEntry Accent = new(
        SettingKey.Accent, SettingsTab.Appearance, "Accent color",
        Keywords: "colour highlight tint " + Options<AccentChoice>(v => v.Title()));
    public static readonly SettingEntry Density = new(
        SettingKey.Density, SettingsTab.Appearance, "Card density",
        Keywords: "spacing size " + Options<CardDensity>(v => v.Title()));
    public static readonly SettingEntry TintedOverlays = new(
        SettingKey.TintedOverlays, SettingsTab.Appearance, "Tinted search and menus",
        Keywords: "overlay palette menu experimental appearance");
    public static readonly SettingEntry PageFrame = new(
        SettingKey.PageFrame, SettingsTab.Appearance, "Frame around the page", PageFrameSection,
        Keywords: "border inset card rounded");
    public static readonly SettingEntry PageFrameWidth = new(
        SettingKey.PageFrameWidth, SettingsTab.Appearance, "Frame width", PageFrameSection,
        Keywords: "border size padding inset");
    public static readonly SettingEntry PageCornerRadius = new(
        SettingKey.PageCornerRadius, SettingsTab.Appearance, "Page corners", PageFrameSection,
        Keywords: "radius round rounded");
    public static readonly SettingEntry PageFrameInFullScreen = new(
        SettingKey.PageFrameInFullScreen, SettingsTab.Appearance, "In full screen", PageFrameSection,
        Keywords: "fullscreen " + Options<FullScreenFrame>(v => v.Title()));

    public static readonly SettingEntry SidebarAutoHides = new(
        SettingKey.SidebarAutoHides, SettingsTab.Sidebar, "Show the hidden sidebar when pointing at the left edge",
        Keywords: "peek hover auto hide");
    public static readonly SettingEntry ThemeTint = new(
        SettingKey.ThemeTint, SettingsTab.Sidebar, "Project theme",
        Keywords: "color colour tint gradient " + Options<OpenBoard.Core.ThemeTint>(v => v.Title()));
    public static readonly SettingEntry SwipeBetweenProjects = new(
        SettingKey.SwipeBetweenProjects, SettingsTab.Sidebar, "Switch projects with scrolling",
        Keywords: "swipe touchpad trackpad gesture scroll space");
    public static readonly SettingEntry SidebarShowsPlanning = new(
        SettingKey.SidebarShowsPlanning, SettingsTab.Sidebar, "Show modules and labels",
        Keywords: "planning hide");

    public static readonly SettingEntry CardStyle = new(
        SettingKey.CardStyle, SettingsTab.Board, "Cards",
        Keywords: "card style acrylic glass solid transparent " + Options<OpenBoard.Core.CardStyle>(v => v.Title()));
    public static readonly SettingEntry ShowTaskId = new(
        SettingKey.ShowTaskId, SettingsTab.Board, "Type and ID", ShowOnCardsSection,
        Keywords: "card identifier kind");
    public static readonly SettingEntry ShowPriority = new(
        SettingKey.ShowPriority, SettingsTab.Board, "Priority", ShowOnCardsSection,
        Keywords: "card");
    public static readonly SettingEntry ShowLabels = new(
        SettingKey.ShowLabels, SettingsTab.Board, "Labels", ShowOnCardsSection,
        Keywords: "card tags");
    public static readonly SettingEntry ShowDueDate = new(
        SettingKey.ShowDueDate, SettingsTab.Board, "Due date", ShowOnCardsSection,
        Keywords: "card deadline");
    public static readonly SettingEntry ShowModule = new(
        SettingKey.ShowModule, SettingsTab.Board, "Module", ShowOnCardsSection,
        Keywords: "card");
    public static readonly SettingEntry ShowBacklogColumn = new(
        SettingKey.ShowBacklogColumn, SettingsTab.Board, "Show the Backlog as the first Kanban column", LanesSection,
        Keywords: "lane hide");
    public static readonly SettingEntry DoneDisplay = new(
        SettingKey.DoneDisplay, SettingsTab.Board, "Done lanes", LanesSection,
        Keywords: "finished completed settled minimize collapse rail hide " + Options<OpenBoard.Core.DoneDisplay>(v => v.Title()));
    public static readonly SettingEntry DoneWindow = new(
        SettingKey.DoneWindow, SettingsTab.Board, "Done lanes show", LanesSection,
        Keywords: "finished completed hide old " + Options<OpenBoard.Core.DoneWindow>(v => v.Title()));

    public static readonly SettingEntry DataFile = new(
        "dataFile", SettingsTab.Data, "Data file",
        Keywords: "location path folder sqlite database storage show in explorer");
    public static readonly SettingEntry AutomaticBackups = new(
        SettingKey.AutomaticBackups, SettingsTab.Data, "Back up automatically every day", BackupsSection,
        Keywords: "backup daily");
    public static readonly SettingEntry BackUpAttachments = new(
        SettingKey.BackUpAttachments, SettingsTab.Data, "Include attachments in backups", BackupsSection,
        Keywords: "attached files images copy restore");
    public static readonly SettingEntry LastBackup = new(
        SettingKey.LastBackupAt, SettingsTab.Data, "Last backup", BackupsSection,
        Keywords: "back up now backups show restore");
    public static readonly SettingEntry Transfer = new(
        "transfer", SettingsTab.Data, "Import or export", MoveDataSection,
        Keywords: "json move copy another computer mac migrate");

    public static readonly SettingEntry AppIconLook = new(
        SettingKey.AppIconLook, SettingsTab.Icon, "Look", AppIconSection,
        Keywords: "taskbar icon " + Options<OpenBoard.Core.AppIconLook>(v => v.Title()));
    public static readonly SettingEntry AppIcon = new(
        SettingKey.AppIcon, SettingsTab.Icon, "App icon", AppIconSection,
        Keywords: "taskbar style " + Options<AppIconStyle>(v => v.Title()));

    public static readonly IReadOnlyList<SettingEntry> All = Enum.GetValues<SettingsTab>()
        .Select(pane => new SettingEntry(PaneId(pane), pane, $"{pane} Settings", Keywords: "preferences"))
        .Concat(new[]
        {
            LaunchPage, NewTaskPosition, ConfirmDeletes, CommandPath, CopyMcpCommand,
            Appearance, Accent, Density, TintedOverlays, PageFrame, PageFrameWidth, PageCornerRadius, PageFrameInFullScreen,
            SidebarAutoHides, ThemeTint, SwipeBetweenProjects, SidebarShowsPlanning,
            CardStyle, ShowTaskId, ShowPriority, ShowLabels, ShowDueDate, ShowModule, ShowBacklogColumn, DoneDisplay, DoneWindow,
            DataFile, AutomaticBackups, BackUpAttachments, LastBackup, Transfer,
            AppIconLook, AppIcon,
        })
        .ToList();

    public static List<SettingEntry> Matching(string query)
    {
        var words = Words(query);
        if (words.Count == 0) return new List<SettingEntry>();
        var found = All.Where(entry => Matches(words, $"{entry.Title} {entry.Section ?? ""} {entry.Keywords}")).ToList();
        var inTitle = found.Where(entry => Matches(words, entry.Title)).ToList();
        var inTitleIds = inTitle.Select(entry => entry.Id).ToHashSet();
        return inTitle.Concat(found.Where(entry => !inTitleIds.Contains(entry.Id))).ToList();
    }

    private static bool Matches(IReadOnlyList<string> words, string text)
    {
        var haystack = Words(text);
        return words.All(word => haystack.Any(token => token.StartsWith(word, StringComparison.Ordinal)));
    }

    private static List<string> Words(string text)
    {
        var folded = Fold(text);
        var result = new List<string>();
        var start = -1;
        for (var i = 0; i < folded.Length; i++)
        {
            var isWordChar = char.IsLetterOrDigit(folded[i]);
            if (isWordChar && start < 0) start = i;
            else if (!isWordChar && start >= 0)
            {
                result.Add(folded[start..i]);
                start = -1;
            }
        }
        if (start >= 0) result.Add(folded[start..]);
        return result;
    }

    private static string Fold(string text)
    {
        var decomposed = text.Normalize(NormalizationForm.FormD);
        var builder = new StringBuilder(decomposed.Length);
        foreach (var ch in decomposed)
        {
            if (CharUnicodeInfo.GetUnicodeCategory(ch) != UnicodeCategory.NonSpacingMark)
                builder.Append(char.ToLowerInvariant(ch));
        }
        return builder.ToString();
    }
}
