using System.Globalization;
using System.Text;

namespace OpenBoard.Core;

public sealed record SettingEntry(string Id, SettingsTab Pane, string Title, string? Section = null, string Keywords = "")
{
    public static string AgentsSection => L10n.Get("Settings_Section_Agents");
    public static string PageFrameSection => L10n.Get("Settings_Section_PageFrame");
    public static string ShowOnCardsSection => L10n.Get("Settings_Section_ShowOnCards");
    public static string LanesSection => L10n.Get("Settings_Section_Lanes");
    public static string BackupsSection => L10n.Get("Settings_Section_Backups");
    public static string MoveDataSection => L10n.Get("Settings_Section_MoveData");
    public static string AppIconSection => L10n.Get("Settings_Section_AppIcon");

    public bool IsPane => Id == PaneId(Pane);

    public string Location => Section is null ? Pane.Title() : $"{Pane.Title()} {L10n.BreadcrumbSeparator} {Section}";

    public static string PaneId(SettingsTab pane) => $"pane-{AppSettings.RawValue(pane)}";

    public static string PaneGlyph(SettingsTab pane) => pane switch
    {
        SettingsTab.General => "\uE713",
        SettingsTab.Appearance => "\uE790",
        SettingsTab.Sidebar => "\uE89F",
        SettingsTab.Board => "\uE8A1",
        SettingsTab.Connectors => "\uE71B",
        SettingsTab.Data => "\uE8B7",
        _ => "\uE91B",
    };

    private static string Options<T>(Func<T, string> title) where T : struct, Enum =>
        string.Join(' ', Enum.GetValues<T>().Select(title));

    private static SettingEntry Make(string id, SettingsTab pane, string titleKey, string? sectionKey = null, string keywords = "")
    {
        var title = L10n.Get(titleKey);
        var englishTitle = L10n.GetEnglish(titleKey);
        var section = sectionKey is null ? null : L10n.Get(sectionKey);
        var englishSection = sectionKey is null ? "" : L10n.GetEnglish(sectionKey);
        var allKeywords = string.Join(' ', new[] { englishTitle, englishSection, keywords }.Where(s => !string.IsNullOrWhiteSpace(s)));
        return new(id, pane, title, section, allKeywords);
    }

    public static SettingEntry DismissDialogsOnOutsideClick => new(
        SettingKey.DismissDialogsOnOutsideClick, SettingsTab.General, "Close dialogs when clicking outside",
        Keywords: "dismiss backdrop overlays");

    public static SettingEntry AppLanguage => Make(
        SettingKey.AppLanguage, SettingsTab.General, "Setting_Language",
        keywords: "locale translation rtl arabic spanish english العربية Español");
    public static SettingEntry LaunchPage => Make(
        SettingKey.LaunchPage, SettingsTab.General, "Setting_LaunchPage",
        keywords: "start startup open " + Options<OpenBoard.Core.LaunchPage>(v => v.Title()));
    public static SettingEntry NewTaskPosition => Make(
        SettingKey.NewTaskPosition, SettingsTab.General, "Setting_NewTaskPosition",
        keywords: "new work item task position order " + Options<OpenBoard.Core.NewTaskPosition>(v => v.Title()));
    public static SettingEntry ConfirmDeletes => Make(
        SettingKey.ConfirmDeletes, SettingsTab.General, "Setting_ConfirmDeletes",
        keywords: "confirm delete warning alert");
    public static SettingEntry CommandPath => Make(
        "commandPath", SettingsTab.General, "Setting_CommandPath", "Settings_Section_Agents",
        keywords: "cli command terminal mcp agent path");
    public static SettingEntry CopyMcpCommand => Make(
        "copyMcpCommand", SettingsTab.General, "Setting_CopyMcpCommand", "Settings_Section_Agents",
        keywords: "claude code mcp server agent wsl windows clipboard connect");

    public static SettingEntry Appearance => Make(
        SettingKey.Appearance, SettingsTab.Appearance, "Setting_Appearance",
        keywords: "appearance mode dark light night system " + Options<AppAppearance>(v => v.Title()));
    public static SettingEntry Accent => Make(
        SettingKey.Accent, SettingsTab.Appearance, "Setting_Accent",
        keywords: "colour highlight tint " + Options<AccentChoice>(v => v.Title()));
    public static SettingEntry Density => Make(
        SettingKey.Density, SettingsTab.Appearance, "Setting_Density",
        keywords: "spacing size " + Options<CardDensity>(v => v.Title()));
    public static SettingEntry TintedOverlays => Make(
        SettingKey.TintedOverlays, SettingsTab.Appearance, "Setting_TintedOverlays",
        keywords: "overlay palette menu experimental appearance");
    public static SettingEntry PageFrame => Make(
        SettingKey.PageFrame, SettingsTab.Appearance, "Setting_PageFrame", "Settings_Section_PageFrame",
        keywords: "border inset card rounded");
    public static SettingEntry PageFrameWidth => Make(
        SettingKey.PageFrameWidth, SettingsTab.Appearance, "Setting_PageFrameWidth", "Settings_Section_PageFrame",
        keywords: "border size padding inset");
    public static SettingEntry PageCornerRadius => Make(
        SettingKey.PageCornerRadius, SettingsTab.Appearance, "Setting_PageCornerRadius", "Settings_Section_PageFrame",
        keywords: "radius round rounded");
    public static SettingEntry PageFrameInFullScreen => Make(
        SettingKey.PageFrameInFullScreen, SettingsTab.Appearance, "Setting_PageFrameInFullScreen", "Settings_Section_PageFrame",
        keywords: "fullscreen " + Options<FullScreenFrame>(v => v.Title()));

    public static SettingEntry SidebarAutoHides => Make(
        SettingKey.SidebarAutoHides, SettingsTab.Sidebar, "Setting_SidebarAutoHides",
        keywords: "peek hover auto hide");
    public static SettingEntry ThemeTint => Make(
        SettingKey.ThemeTint, SettingsTab.Sidebar, "Setting_ThemeTint",
        keywords: "color colour tint gradient " + Options<OpenBoard.Core.ThemeTint>(v => v.Title()));
    public static SettingEntry SwipeBetweenProjects => Make(
        SettingKey.SwipeBetweenProjects, SettingsTab.Sidebar, "Setting_SwipeBetweenProjects",
        keywords: "swipe touchpad trackpad gesture scroll space");
    public static SettingEntry SidebarShowsPlanning => Make(
        SettingKey.SidebarShowsPlanning, SettingsTab.Sidebar, "Setting_SidebarShowsPlanning",
        keywords: "planning hide");

    public static SettingEntry CardStyle => Make(
        SettingKey.CardStyle, SettingsTab.Board, "Setting_CardStyle",
        keywords: "card style acrylic glass solid transparent " + Options<OpenBoard.Core.CardStyle>(v => v.Title()));
    public static SettingEntry ShowTaskId => Make(
        SettingKey.ShowTaskId, SettingsTab.Board, "Setting_ShowTaskId", "Settings_Section_ShowOnCards",
        keywords: "card identifier kind");
    public static SettingEntry ShowPriority => Make(
        SettingKey.ShowPriority, SettingsTab.Board, "Setting_ShowPriority", "Settings_Section_ShowOnCards",
        keywords: "card");
    public static SettingEntry ShowLabels => Make(
        SettingKey.ShowLabels, SettingsTab.Board, "Setting_ShowLabels", "Settings_Section_ShowOnCards",
        keywords: "card tags");
    public static SettingEntry ShowDueDate => Make(
        SettingKey.ShowDueDate, SettingsTab.Board, "Setting_ShowDueDate", "Settings_Section_ShowOnCards",
        keywords: "card deadline");
    public static SettingEntry ShowModule => Make(
        SettingKey.ShowModule, SettingsTab.Board, "Setting_ShowModule", "Settings_Section_ShowOnCards",
        keywords: "card");
    public static SettingEntry ShowBacklogColumn => Make(
        SettingKey.ShowBacklogColumn, SettingsTab.Board, "Setting_ShowBacklogColumn", "Settings_Section_Lanes",
        keywords: "lane hide");
    public static SettingEntry DoneDisplay => Make(
        SettingKey.DoneDisplay, SettingsTab.Board, "Setting_DoneDisplay", "Settings_Section_Lanes",
        keywords: "finished completed settled minimize collapse rail hide " + Options<OpenBoard.Core.DoneDisplay>(v => v.Title()));
    public static SettingEntry DoneWindow => Make(
        SettingKey.DoneWindow, SettingsTab.Board, "Setting_DoneWindow", "Settings_Section_Lanes",
        keywords: "finished completed hide old " + Options<OpenBoard.Core.DoneWindow>(v => v.Title()));

    public static SettingEntry DataFile => Make(
        "dataFile", SettingsTab.Data, "Setting_DataFile",
        keywords: "location path folder sqlite database storage show in explorer");
    public static SettingEntry AutomaticBackups => Make(
        SettingKey.AutomaticBackups, SettingsTab.Data, "Setting_AutomaticBackups", "Settings_Section_Backups",
        keywords: "backup daily");
    public static SettingEntry BackUpAttachments => Make(
        SettingKey.BackUpAttachments, SettingsTab.Data, "Setting_BackUpAttachments", "Settings_Section_Backups",
        keywords: "attached files images copy restore");
    public static SettingEntry LastBackup => Make(
        SettingKey.LastBackupAt, SettingsTab.Data, "Setting_LastBackup", "Settings_Section_Backups",
        keywords: "back up now backups show restore");
    public static SettingEntry Transfer => Make(
        "transfer", SettingsTab.Data, "Setting_Transfer", "Settings_Section_MoveData",
        keywords: "json move copy another computer mac migrate");

    public static SettingEntry AppIconLook => Make(
        SettingKey.AppIconLook, SettingsTab.Icon, "Setting_AppIconLook", "Settings_Section_AppIcon",
        keywords: "taskbar icon " + Options<OpenBoard.Core.AppIconLook>(v => v.Title()));
    public static SettingEntry AppIcon => Make(
        SettingKey.AppIcon, SettingsTab.Icon, "Setting_AppIcon", "Settings_Section_AppIcon",
        keywords: "taskbar style " + Options<AppIconStyle>(v => v.Title()));

    public static IReadOnlyList<SettingEntry> All => Enum.GetValues<SettingsTab>()
        .Select(pane => new SettingEntry(PaneId(pane), pane, L10n.Format("Settings_PaneTitleFormat", pane.Title()),
            Keywords: $"{pane} Settings preferences"))
        .Concat(new[]
        {
            AppLanguage, LaunchPage, NewTaskPosition, ConfirmDeletes, DismissDialogsOnOutsideClick, CommandPath, CopyMcpCommand,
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
