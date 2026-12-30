using System.Text.Json;
using System.Text.Json.Nodes;

namespace OpenBoard.Core;

public static class SettingKey
{
    public const string Appearance = "appearance";
    public const string AppLanguage = "language";
    public const string Accent = "accent";
    public const string TintedOverlays = "tintedOverlays";
    public const string AppIcon = "appIcon";
    public const string AppIconLook = "appIconLook";
    public const string Density = "cardDensity";
    public const string ShowTaskId = "showTaskID";
    public const string ShowPriority = "showPriority";
    public const string ShowDueDate = "showDueDate";
    public const string ShowLabels = "showLabels";
    public const string ShowModule = "showModule";
    public const string ShowBacklogColumn = "showBacklogColumn";
    public const string DoneDisplay = "doneDisplay";
    public const string WorkLayout = "workLayout";
    public const string DoneWindow = "doneWindow";
    public const string Swimlanes = "swimlanes";
    public const string LaunchPage = "launchPage";
    public const string LastProjectId = "lastProjectID";
    public const string NewTaskPosition = "newTaskPosition";
    public const string ConfirmDeletes = "confirmDeletes";
    public const string DismissDialogsOnOutsideClick = "dismissDialogsOnOutsideClick";
    public const string AutomaticBackups = "automaticBackups";
    public const string BackUpAttachments = "backUpAttachments";
    public const string LastBackupAt = "lastBackupAt";
    public const string SettingsTab = "settingsTab";
    public const string SwipeBetweenProjects = "swipeBetweenProjects";
    public const string ThemeTint = "themeTint";
    public const string LiveNotesPreview = "liveNotesPreview";
    public const string SidebarShowsPlanning = "sidebarShowsPlanning";
    public const string InspectorWidth = "inspectorWidth";
    public const string SidebarWidth = "sidebarWidth";
    public const string FoldedSidebarSections = "foldedSidebarSections";
    public const string SidebarAutoHides = "sidebarAutoHides";
    public const string CardStyle = "cardStyle";
    public const string BoardPrefs = "boardPrefs";
    public const string PageFrame = "pageFrame";
    public const string PageFrameWidth = "pageFrameWidth";
    public const string PageCornerRadius = "pageCornerRadius";
    public const string PageFrameInFullScreen = "pageFrameInFullScreen";
    public const string WindowBounds = "windowBounds";
    public const string OnboardingVersion = "onboardingVersion";
}

public static class Inspector
{
    public const double DefaultWidth = 356;
    /// Narrower, and the due date no longer fits beside its buttons.
    public const double MinWidth = 320;
    /// The board keeps at least this much.
    private const double PageWidth = 400;

    public static double Width(double preferred, double available) =>
        Math.Clamp(preferred, MinWidth, Math.Max(MinWidth, available - PageWidth));

    /// The smallest the notes get, one line; longer ones grow with their text.
    public const double MinNotesHeight = 34;

    /// The height the notes need for the panel's content, <paramref name="content"/> tall with them at
    /// <paramref name="notes"/>, to reach the bottom of a panel showing <paramref name="shown"/>.
    public static double NotesHeight(double notes, double content, double shown) =>
        Math.Max(MinNotesHeight, Math.Floor(notes + (shown - content) + 0.001));
}

public static class Sidebar
{
    public const double DefaultWidth = 250;
    public const double MinWidth = 210;
    public const double MaxWidth = 320;
}

public static class PageFrame
{
    public const double DefaultWidth = 8;
    public const double DefaultCornerRadius = 10;
    public const double MinWidth = 2, MaxWidth = 16;
    public const double MinCorner = 0, MaxCorner = 20;
}

public static class BoardSettings
{
    public static readonly HashSet<string> Keys = new(StringComparer.Ordinal)
    {
        SettingKey.Density,
        SettingKey.ShowTaskId,
        SettingKey.ShowPriority,
        SettingKey.ShowDueDate,
        SettingKey.ShowLabels,
        SettingKey.ShowModule,
        SettingKey.ShowBacklogColumn,
        SettingKey.DoneDisplay,
        SettingKey.WorkLayout,
        SettingKey.DoneWindow,
        SettingKey.Swimlanes,
        SettingKey.CardStyle,
    };

    public static bool IsKey(string key) => Keys.Contains(key);
}

public sealed class AppSettings
{
    private static readonly Dictionary<string, JsonNode> Defaults = new()
    {
        [SettingKey.Appearance] = "system",
        [SettingKey.AppLanguage] = L10n.SystemTag,
        [SettingKey.Accent] = "system",
        [SettingKey.TintedOverlays] = false,
        [SettingKey.AppIcon] = "columns",
        [SettingKey.AppIconLook] = "light",
        [SettingKey.Density] = "comfortable",
        [SettingKey.ShowTaskId] = true,
        [SettingKey.ShowPriority] = true,
        [SettingKey.ShowDueDate] = true,
        [SettingKey.ShowLabels] = true,
        [SettingKey.ShowModule] = true,
        [SettingKey.ShowBacklogColumn] = true,
        [SettingKey.DoneDisplay] = "expanded",
        [SettingKey.WorkLayout] = "kanban",
        [SettingKey.DoneWindow] = "month",
        [SettingKey.Swimlanes] = "none",
        [SettingKey.LaunchPage] = "lastProject",
        [SettingKey.NewTaskPosition] = "bottom",
        [SettingKey.ConfirmDeletes] = true,
        [SettingKey.DismissDialogsOnOutsideClick] = true,
        [SettingKey.AutomaticBackups] = true,
        [SettingKey.BackUpAttachments] = true,
        [SettingKey.SwipeBetweenProjects] = true,
        [SettingKey.ThemeTint] = "window",
        [SettingKey.LiveNotesPreview] = false,
        [SettingKey.SidebarShowsPlanning] = true,
        [SettingKey.InspectorWidth] = Inspector.DefaultWidth,
        [SettingKey.SidebarWidth] = Sidebar.DefaultWidth,
        [SettingKey.FoldedSidebarSections] = "",
        [SettingKey.SidebarAutoHides] = true,
        [SettingKey.CardStyle] = "glass",
        [SettingKey.PageFrame] = true,
        [SettingKey.PageFrameWidth] = PageFrame.DefaultWidth,
        [SettingKey.PageCornerRadius] = PageFrame.DefaultCornerRadius,
        [SettingKey.PageFrameInFullScreen] = "keep",
        [SettingKey.SettingsTab] = "general",
        [SettingKey.OnboardingVersion] = 0,
    };

    private readonly string? path;
    private readonly JsonObject values;
    private readonly object gate = new();
    private string? boardProjectId;

    public event Action<string>? Changed;

    public string? BoardProjectId
    {
        get { lock (gate) return boardProjectId; }
    }

    private AppSettings(string? path, JsonObject values)
    {
        this.path = path;
        this.values = values;
    }

    public void UseBoardProject(string? projectId)
    {
        lock (gate)
        {
            if (boardProjectId == projectId) return;
            boardProjectId = projectId;
        }
        Changed?.Invoke(SettingKey.BoardPrefs);
    }

    public static AppSettings Load(string path)
    {
        JsonObject values;
        try
        {
            values = File.Exists(path) ? JsonNode.Parse(File.ReadAllText(path)) as JsonObject ?? new JsonObject() : new JsonObject();
        }
        catch (Exception exception) when (exception is IOException or JsonException or UnauthorizedAccessException)
        {
            values = new JsonObject();
        }
        return new AppSettings(path, values);
    }

    public static AppSettings ForTest(string path, string? assignments)
    {
        var settings = new AppSettings(path, new JsonObject());
        foreach (var pair in (assignments ?? "").Split(',', StringSplitOptions.RemoveEmptyEntries))
        {
            var parts = pair.Split('=', 2);
            if (parts.Length != 2) continue;
            JsonNode value = bool.TryParse(parts[1], out var flag) ? flag
                : double.TryParse(parts[1], System.Globalization.NumberStyles.Float, System.Globalization.CultureInfo.InvariantCulture, out var number) ? number
                : parts[1];
            settings.values[parts[0]] = value;
        }
        settings.Save();
        return settings;
    }

    public static AppSettings InMemory() => new(null, new JsonObject());

    public string String(string key)
    {
        var node = Node(key);
        return node is JsonValue value && value.TryGetValue<string>(out var text) ? text : node?.ToString() ?? "";
    }

    public bool Bool(string key)
    {
        var node = Node(key);
        if (node is JsonValue value)
        {
            if (value.TryGetValue<bool>(out var flag)) return flag;
            if (value.TryGetValue<string>(out var text)) return text == "true" || text == "1";
            if (value.TryGetValue<double>(out var number)) return number != 0;
        }
        return false;
    }

    public double Double(string key)
    {
        var node = Node(key);
        if (node is JsonValue value)
        {
            if (value.TryGetValue<double>(out var number)) return number;
            if (value.TryGetValue<string>(out var text) && double.TryParse(text, System.Globalization.NumberStyles.Float,
                    System.Globalization.CultureInfo.InvariantCulture, out var parsed)) return parsed;
        }
        return 0;
    }

    public T Choice<T>(string key, T fallback) where T : struct, Enum =>
        Enum.TryParse<T>(String(key), ignoreCase: true, out var value) && Enum.IsDefined(value) ? value : fallback;

    public bool Has(string key)
    {
        lock (gate)
        {
            if (BoardSettings.IsKey(key) && boardProjectId is { } id && ProjectBoard(id, create: false) is { } prefs && prefs.ContainsKey(key))
                return true;
            return values.ContainsKey(key);
        }
    }

    public void Set(string key, string value) => Put(key, value);
    public void Set(string key, bool value) => Put(key, value);
    public void Set(string key, double value) => Put(key, value);
    public void Set<T>(string key, T value) where T : struct, Enum => Put(key, RawValue(value));

    public static string RawValue<T>(T value) where T : struct, Enum
    {
        var name = value.ToString();
        return char.ToLowerInvariant(name[0]) + name[1..];
    }

    private JsonNode? Node(string key)
    {
        lock (gate)
        {
            if (BoardSettings.IsKey(key) && boardProjectId is { } id
                && ProjectBoard(id, create: false) is { } prefs
                && prefs.TryGetPropertyValue(key, out var projectNode) && projectNode is not null)
                return projectNode;
            if (values.TryGetPropertyValue(key, out var node) && node is not null) return node;
        }
        return Defaults.TryGetValue(key, out var fallback) ? fallback : null;
    }

    private JsonObject? ProjectBoard(string projectId, bool create)
    {
        if (values[SettingKey.BoardPrefs] is not JsonObject prefs)
        {
            if (!create) return null;
            prefs = new JsonObject();
            values[SettingKey.BoardPrefs] = prefs;
        }
        if (prefs[projectId] is JsonObject project) return project;
        if (!create) return null;
        project = new JsonObject();
        prefs[projectId] = project;
        return project;
    }

    private void Put(string key, JsonNode value)
    {
        lock (gate)
        {
            if (BoardSettings.IsKey(key) && boardProjectId is { } id)
            {
                var prefs = ProjectBoard(id, create: true)!;
                if (prefs.TryGetPropertyValue(key, out var old) && JsonNode.DeepEquals(old, value)) return;
                prefs[key] = value;
            }
            else
            {
                if (values.TryGetPropertyValue(key, out var old) && JsonNode.DeepEquals(old, value)) return;
                values[key] = value;
            }
        }
        Save();
        Changed?.Invoke(key);
    }

    private void Save()
    {
        if (path is null) return;
        string text;
        lock (gate) text = values.ToJsonString(new JsonSerializerOptions { WriteIndented = true });
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(path)!);
            var temporary = path + ".tmp";
            File.WriteAllText(temporary, text);
            File.Move(temporary, path, overwrite: true);
        }
        catch (Exception exception) when (exception is IOException or UnauthorizedAccessException)
        {
        }
    }
}

public enum AppAppearance { System, Light, Dark }

public enum AccentChoice { System, Indigo, Blue, Purple, Pink, Red, Orange, Green, Teal, Graphite }

public enum CardDensity { Comfortable, Compact }

public enum DoneWindow { Week, Month, All }

public enum DoneDisplay { Expanded, Collapsed, Hidden }

public enum SwimlaneGroup { None, Module, Priority, Label }

public enum LaunchPage { Home, LastProject }

public enum WorkLayout { Kanban, List }

public enum CardStyle { Solid, Glass }

public enum FullScreenFrame { Keep, Hide }

public enum NewTaskPosition { Top, Bottom }

public enum ThemeTint { Window, Sidebar, Off }

public enum SettingsTab { General, Appearance, Sidebar, Board, Data, Icon, Connectors }

public enum AppIconStyle { Columns, Roadmap, Checkmark, Stack, Cycle, Forward, Modules, Progress, Checklist, Focus }

public enum AppIconLook { Light, Dark }

public static class SettingTitles
{
    public static string Title(this SettingsTab tab) => tab switch
    {
        SettingsTab.General => L10n.Get("Settings_Tab_General"),
        SettingsTab.Appearance => L10n.Get("Settings_Tab_Appearance"),
        SettingsTab.Sidebar => L10n.Get("Settings_Tab_Sidebar"),
        SettingsTab.Board => L10n.Get("Settings_Tab_Board"),
        SettingsTab.Data => L10n.Get("Settings_Tab_Data"),
        SettingsTab.Connectors => L10n.Get("Settings_Tab_Connectors"),
        _ => L10n.Get("Settings_Tab_Icon"),
    };

    public static string Title(this AppAppearance value) => value switch
    {
        AppAppearance.Light => L10n.Get("Opt_Appearance_Light"),
        AppAppearance.Dark => L10n.Get("Opt_Appearance_Dark"),
        _ => L10n.Get("Opt_Appearance_System"),
    };
    public static string Title(this AccentChoice value) => value switch
    {
        AccentChoice.System => L10n.Get("Opt_Accent_System"),
        AccentChoice.Graphite => L10n.Get("Color_Graphite"),
        _ => Palette.Title(SettingsRaw(value)),
    };
    public static string? Hex(this AccentChoice value) => value switch
    {
        AccentChoice.System => null,
        AccentChoice.Graphite => "#69797E",
        _ => Palette.Hex(SettingsRaw(value)),
    };
    public static string Title(this CardDensity value) => value == CardDensity.Compact ? L10n.Get("Opt_Density_Compact") : L10n.Get("Opt_Density_Comfortable");
    public static double Padding(this CardDensity value) => value == CardDensity.Compact ? 8 : 12;
    public static double Spacing(this CardDensity value) => value == CardDensity.Compact ? 6 : 8;
    public static string Title(this DoneDisplay value) => value switch
    {
        DoneDisplay.Collapsed => L10n.Get("Opt_DoneDisplay_Collapsed"),
        DoneDisplay.Hidden => L10n.Get("Opt_DoneDisplay_Hidden"),
        _ => L10n.Get("Opt_DoneDisplay_Expanded"),
    };

    public static string Title(this DoneWindow value) => value switch
    {
        DoneWindow.Week => L10n.Get("Opt_DoneWindow_Week"),
        DoneWindow.Month => L10n.Get("Opt_DoneWindow_Month"),
        _ => L10n.Get("Opt_DoneWindow_All"),
    };

    public static string Title(this SwimlaneGroup value) => value switch
    {
        SwimlaneGroup.Module => L10n.Get("Opt_Swimlane_Module"),
        SwimlaneGroup.Priority => L10n.Get("Opt_Swimlane_Priority"),
        SwimlaneGroup.Label => L10n.Get("Opt_Swimlane_Label"),
        _ => L10n.Get("Opt_Swimlane_None"),
    };

    public static long? CutoffMillis(this DoneWindow value) => value switch
    {
        DoneWindow.Week => Day.NowMillis - 7L * 86_400_000,
        DoneWindow.Month => Day.NowMillis - 30L * 86_400_000,
        _ => null,
    };

    public static string Title(this LaunchPage value) => value == LaunchPage.Home ? L10n.Get("Opt_Launch_Home") : L10n.Get("Opt_Launch_LastProject");
    public static string Title(this WorkLayout value) => value == WorkLayout.List ? L10n.Get("Opt_Layout_List") : L10n.Get("Opt_Layout_Kanban");
    public static string Glyph(this WorkLayout value) => value == WorkLayout.List ? "" : "";
    public static string Title(this CardStyle value) => value == CardStyle.Solid ? L10n.Get("Opt_CardStyle_Solid") : L10n.Get("Opt_CardStyle_Glass");
    public static string Title(this FullScreenFrame value) => value == FullScreenFrame.Hide ? L10n.Get("Opt_FullScreen_Hide") : L10n.Get("Opt_FullScreen_Keep");
    public static string Title(this NewTaskPosition value) => value == NewTaskPosition.Top ? L10n.Get("Opt_NewTaskPos_Top") : L10n.Get("Opt_NewTaskPos_Bottom");
    public static string Title(this ThemeTint value) => value switch
    {
        ThemeTint.Sidebar => L10n.Get("Opt_ThemeTint_Sidebar"),
        ThemeTint.Off => L10n.Get("Opt_ThemeTint_Off"),
        _ => L10n.Get("Opt_ThemeTint_Window"),
    };
    public static string Title(this AppIconLook value) => value == AppIconLook.Dark ? L10n.Get("Opt_Appearance_Dark") : L10n.Get("Opt_Appearance_Light");
    public static string Title(this AppIconStyle value) => value switch
    {
        AppIconStyle.Columns => L10n.Get("Opt_IconStyle_Columns"),
        AppIconStyle.Roadmap => L10n.Get("Opt_IconStyle_Roadmap"),
        AppIconStyle.Checkmark => L10n.Get("Opt_IconStyle_Checkmark"),
        AppIconStyle.Stack => L10n.Get("Opt_IconStyle_Stack"),
        AppIconStyle.Cycle => L10n.Get("Opt_IconStyle_Cycle"),
        AppIconStyle.Forward => L10n.Get("Opt_IconStyle_Forward"),
        AppIconStyle.Modules => L10n.Get("Opt_IconStyle_Modules"),
        AppIconStyle.Progress => L10n.Get("Opt_IconStyle_Progress"),
        AppIconStyle.Checklist => L10n.Get("Opt_IconStyle_Checklist"),
        _ => L10n.Get("Opt_IconStyle_Focus"),
    };

    private static string SettingsRaw<T>(T value) where T : struct, Enum => AppSettings.RawValue(value);
}
