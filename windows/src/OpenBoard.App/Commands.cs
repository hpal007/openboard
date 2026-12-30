using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using OpenBoard.Core;
using Windows.System;

namespace OpenBoard.App;

public sealed record AppCommand(
    string Id,
    string Title,
    string? Glyph,
    VirtualKey Key,
    VirtualKeyModifiers Modifiers,
    Func<bool> IsEnabled,
    Action Run,
    IReadOnlyList<(VirtualKey Key, VirtualKeyModifiers Modifiers)>? ExtraShortcuts = null,
    string? SubmenuTitle = null)
{
    public bool HasShortcut => Key != VirtualKey.None;

    public IEnumerable<(VirtualKey Key, VirtualKeyModifiers Modifiers)> AllShortcuts
    {
        get
        {
            if (HasShortcut) yield return (Key, Modifiers);
            if (ExtraShortcuts is null) yield break;
            foreach (var extra in ExtraShortcuts) yield return extra;
        }
    }

    public string ShortcutText => HasShortcut ? FormatShortcut(Key, Modifiers) : "";

    public string AllShortcutsText => string.Join(" / ", AllShortcuts.Select(pair => FormatShortcut(pair.Key, pair.Modifiers)));

    private static string FormatShortcut(VirtualKey key, VirtualKeyModifiers modifiers)
    {
        var parts = new List<string>();
        if (modifiers.HasFlag(VirtualKeyModifiers.Control)) parts.Add("Ctrl");
        if (modifiers.HasFlag(VirtualKeyModifiers.Menu)) parts.Add("Alt");
        if (modifiers.HasFlag(VirtualKeyModifiers.Shift)) parts.Add("Shift");
        parts.Add(KeyName(key));
        return string.Join("+", parts);
    }

    private static string KeyName(VirtualKey key) => key switch
    {
        >= VirtualKey.Number0 and <= VirtualKey.Number9 => ((int)key - (int)VirtualKey.Number0).ToString(),
        VirtualKey.Enter => "Enter",
        VirtualKey.Tab => "Tab",
        VirtualKey.Left => "Left",
        VirtualKey.Right => "Right",
        VirtualKey.Delete => "Del",
        Commands.Comma => ",",
        Commands.Slash => "/",
        Commands.OpenBracket => "[",
        Commands.CloseBracket => "]",
        _ => key.ToString(),
    };
}

public static class Commands
{
    public const VirtualKey Comma = (VirtualKey)188;
    public const VirtualKey Slash = (VirtualKey)191;
    public const VirtualKey OpenBracket = (VirtualKey)219;
    public const VirtualKey CloseBracket = (VirtualKey)221;
    private const VirtualKeyModifiers Ctrl = VirtualKeyModifiers.Control;
    private const VirtualKeyModifiers CtrlShift = VirtualKeyModifiers.Control | VirtualKeyModifiers.Shift;
    private const VirtualKeyModifiers CtrlAlt = VirtualKeyModifiers.Control | VirtualKeyModifiers.Menu;
    private const VirtualKeyModifiers Alt = VirtualKeyModifiers.Menu;
    private const VirtualKeyModifiers None = VirtualKeyModifiers.None;

    public static List<(string Key, string Title, List<AppCommand?> Items)> Menus(MainWindow shell)
    {
        var model = shell.Model;
        bool HasSpace() => model.SpaceProject is not null;
        bool HasProject() => model.SelectedProject is not null;
        bool HasTask() => model.SelectedTask is not null;
        void WithSpace(Action<Project> action)
        {
            if (model.SpaceProject is { } project) action(project);
        }
        void WithTask(Action<TaskItem> action)
        {
            if (model.SelectedTask is { } task) action(task);
        }
        AppCommand C(string id, string title, string? glyph, VirtualKey key, VirtualKeyModifiers modifiers, Func<bool> enabled, Action run,
            params (VirtualKey Key, VirtualKeyModifiers Modifiers)[] extraShortcuts) =>
            new(id, title, glyph, key, modifiers, enabled, run, extraShortcuts.Length == 0 ? null : extraShortcuts);
        bool Always() => true;

        var file = new List<AppCommand?>
        {
            C("new-task", L10n.Get("Cmd_NewWorkItem"), "", VirtualKey.N, Ctrl, Always, () => model.BeginNewTask()),
            C("new-project", L10n.Get("Cmd_NewProject"), "", VirtualKey.N, CtrlShift, Always, model.BeginNewProject),
            null,
            C("import", L10n.Get("Cmd_Import"), "", VirtualKey.I, CtrlShift, Always, () => _ = DataTransfer.Import(shell)),
            C("export", L10n.Get("Cmd_Export"), "", VirtualKey.E, CtrlShift, Always, () => _ = DataTransfer.Export(shell)),
            null,
            C("connectors", "Connectors…", "\uE71B", VirtualKey.K, CtrlAlt, Always, () => shell.OpenSettings(SettingsTab.Connectors)),
            C("run-connectors", "Run All Connectors", "\uE895", VirtualKey.F5, Ctrl, Always, model.RunAllConnectors),
            C("settings", L10n.Get("Cmd_Settings"), "", Comma, Ctrl, Always, () => shell.OpenSettings()),
            null,
            C("exit", L10n.Get("Cmd_Exit"), null, VirtualKey.None, None, Always, shell.Close),
        };

        var view = new List<AppCommand?>
        {
            C("search", L10n.Get("Cmd_Search"), "", VirtualKey.K, Ctrl, Always, () => model.IsSearching = true, (VirtualKey.P, CtrlShift)),
            null,
            C("home", L10n.Get("Cmd_Home"), "", VirtualKey.Number0, Ctrl, Always, () => model.Destination = Destination.Home),
        };
        for (var index = 0; index < ProjectTabs.All.Length; index++)
        {
            var tab = ProjectTabs.All[index];
            view.Add(C($"tab-{AppSettings.RawValue(tab)}", tab.Title(), tab.Glyph(), VirtualKey.Number1 + index, Ctrl, HasProject,
                () => model.ProjectTab = tab));
        }
        view.AddRange(new[]
        {
            null,
            C("next-project", L10n.Get("Cmd_NextProject"), L10n.Arrow(forward: true), VirtualKey.Right, CtrlAlt, HasSpace, () => shell.Sidebar.ShowAdjacent(1), (VirtualKey.Tab, Ctrl)),
            C("previous-project", L10n.Get("Cmd_PreviousProject"), L10n.Arrow(forward: false), VirtualKey.Left, CtrlAlt, HasSpace, () => shell.Sidebar.ShowAdjacent(-1), (VirtualKey.Tab, CtrlShift)),
            C("all-projects", L10n.Get("Cmd_AllProjects"), "", VirtualKey.P, Ctrl, () => model.Projects.Count > 0, model.ShowProjectList),
        });
        foreach (var (target, index) in model.Projects.Take(9).Select((item, position) => (item, position)))
        {
            view.Add(new AppCommand($"go-{target.Key}", L10n.Format("Cmd_GoToTarget", target.Name), null, VirtualKey.Number1 + index, Alt, Always,
                () => model.Pager.Show(target.Id, model), SubmenuTitle: target.Name));
        }
        var doneDisplay = shell.Settings.Choice(SettingKey.DoneDisplay, DoneDisplay.Expanded);
        view.AddRange(new[]
        {
            null,
            C("toggle-done", L10n.Get(doneDisplay == DoneDisplay.Expanded ? "Cmd_CollapseDoneLanes" : "Cmd_ExpandDoneLanes"),
                L10n.Chevron(forward: doneDisplay == DoneDisplay.Expanded), VirtualKey.D, CtrlShift, HasProject,
                () => shell.Settings.Set(SettingKey.DoneDisplay, doneDisplay == DoneDisplay.Expanded ? DoneDisplay.Collapsed : DoneDisplay.Expanded)),
            C("hide-done", L10n.Get(doneDisplay == DoneDisplay.Hidden ? "Cmd_ShowDoneLanes" : "Cmd_HideDoneLanes"),
                doneDisplay == DoneDisplay.Hidden ? "\uE7B3" : "\uED1A", VirtualKey.None, None, HasProject,
                () => shell.Settings.Set(SettingKey.DoneDisplay, doneDisplay == DoneDisplay.Hidden ? DoneDisplay.Expanded : DoneDisplay.Hidden)),
            null,
            C("frame", L10n.Get(model.ShowsPageFrame ? "Cmd_HidePageFrame" : "Cmd_ShowPageFrame"), "", VirtualKey.F, CtrlAlt, Always,
                () => model.ShowsPageFrame = !model.ShowsPageFrame),
            C("sidebar", L10n.Get(model.IsSidebarVisible ? "Cmd_HideSidebar" : "Cmd_ShowSidebar"), "", VirtualKey.S, Ctrl, Always, model.ToggleSidebar),
        });

        var project = new List<AppCommand?>
        {
            C("change-icon", L10n.Get("Cmd_ChangeIcon"), "", VirtualKey.I, CtrlAlt, HasSpace, () => WithSpace(model.ChangeIcon)),
            C("rename-project", L10n.Get("Common_Rename"), "", VirtualKey.R, CtrlAlt, HasSpace, () => WithSpace(model.BeginRename)),
            C("edit-theme", L10n.Get("Cmd_EditTheme"), "", VirtualKey.T, CtrlShift, HasSpace, () => WithSpace(model.EditTheme)),
            C("project-settings", L10n.Get("Cmd_ProjectSettings"), "", Comma, CtrlAlt, HasSpace, () => WithSpace(p => model.ProjectBeingEdited = p)),
            null,
            C("new-module", L10n.Get("Cmd_NewModule"), "", VirtualKey.M, CtrlAlt, HasSpace, () => WithSpace(model.NewModule)),
            null,
            C("export-project", L10n.Get("Cmd_ExportProject"), "", VirtualKey.E, CtrlAlt, HasSpace, () => WithSpace(p => _ = DataTransfer.ExportProject(shell, p))),
            C("archived-items", L10n.Get("Cmd_ArchivedWorkItems"), "", VirtualKey.None, None, HasSpace, () => WithSpace(p => model.ArchiveProjectId = p.Id)),
            C("manage-projects", L10n.Get("Cmd_ManageProjects"), "", VirtualKey.P, CtrlAlt, Always, () => model.IsManagingProjects = true),
            null,
            C("archive-project", L10n.Get("Cmd_ArchiveProject"), "", VirtualKey.A, CtrlAlt, HasSpace, () => WithSpace(model.ArchiveProject)),
            C("delete-project", L10n.Get("Cmd_DeleteProject"), "", VirtualKey.None, None, HasSpace, () => WithSpace(p => model.ProjectPendingDeletion = p)),
        };

        var task = new List<AppCommand?>
        {
            C("open-task", L10n.Get("Common_OpenEllipsis"), "", VirtualKey.O, Ctrl, HasTask, () => WithTask(model.OpenInSheet)),
            C("attach-file", L10n.Get("Cmd_AttachFile"), "\uE723", VirtualKey.A, CtrlShift, () => model.ShowsInspector, shell.AttachFiles),
            C("attach-image", L10n.Get("Cmd_AttachImage"), "\uEB9F", VirtualKey.G, CtrlShift, () => model.ShowsInspector, shell.AttachImage),
            C("add-subtask", "Add Subtask…", "\uE710", VirtualKey.J, CtrlShift, () => model.ShowsInspector, shell.FocusSubtask),
            C("add-link", L10n.Get("Cmd_AddLink"), "", VirtualKey.L, Ctrl, HasTask, () => WithTask(t => model.TaskAddingLink = t)),
            C("rename-task", L10n.Get("Common_Rename"), "", VirtualKey.R, CtrlShift, HasTask, () => WithTask(t => model.RenamingTaskId = t.Id)),
            null,
            C("next-lane", L10n.Get("Cmd_MoveNextLane"), L10n.Arrow(forward: true), CloseBracket, Ctrl,
                () => model.SelectedTask is { } t && model.CanMoveTask(t, 1), () => WithTask(t => model.MoveTaskByLanes(t, 1))),
            C("previous-lane", L10n.Get("Cmd_MovePreviousLane"), L10n.Arrow(forward: false), OpenBracket, Ctrl,
                () => model.SelectedTask is { } t && model.CanMoveTask(t, -1), () => WithTask(t => model.MoveTaskByLanes(t, -1))),
            C("mark-done", L10n.Get("Cmd_MarkDone"), "", VirtualKey.Enter, Ctrl,
                () => model.SelectedTask is { Status: not TaskStatus.Done }, () => WithTask(t => model.SetTaskStatus(TaskStatus.Done, t))),
            null,
            C("release-task", L10n.Get("Cmd_ReleaseFromAgent"), "\uE945", VirtualKey.L, CtrlAlt,
                () => model.SelectedTask is { } t && t.AgentSession.Holds(), () => WithTask(model.ReleaseTask)),
            C("archive-task", L10n.Get("Cmd_ArchiveTask"), "", VirtualKey.None, None, HasTask, () => WithTask(model.ArchiveTask)),
            C("delete-task", L10n.Get("Cmd_DeleteTask"), "", VirtualKey.None, None, HasTask, () => WithTask(model.RequestDelete)),
        };

        var help = new List<AppCommand?>
        {
            C("shortcuts", L10n.Get("Cmd_KeyboardShortcuts"), "", Slash, Ctrl, Always, () => shell.ShowShortcuts()),
            C("agent-guide", L10n.Get("Cmd_AgentGuide"), "", VirtualKey.None, None, Always, () => shell.ShowAgentGuide()),
            C("about", L10n.Get("Cmd_About"), "", VirtualKey.None, None, Always, () => shell.ShowAbout()),
        };

        return new()
        {
            ("file", L10n.Get("Menu_File"), file),
            ("view", L10n.Get("Menu_View"), view),
            ("project", L10n.Get("Menu_Project"), project),
            ("task", L10n.Get("Menu_Task"), task),
            ("help", L10n.Get("Menu_Help"), help),
        };
    }

    public static IEnumerable<AppCommand> All(MainWindow shell) =>
        Menus(shell).SelectMany(menu => menu.Items).OfType<AppCommand>();

    public static void Fill(MenuBar bar, MainWindow shell)
    {
        bar.Items.Clear();
        foreach (var (key, title, items) in Menus(shell))
        {
            var menu = new MenuBarItem { Title = title };
            if (Ui.UsesTintedOverlays)
            {
                menu.Resources["MenuFlyoutPresenterBackground"] = Ui.OverlayBackground();
                menu.Resources["OverlayCornerRadius"] = new Microsoft.UI.Xaml.CornerRadius(12);
            }
            AutomationProperties.SetAutomationId(menu, $"menu-{key}");
            List<AppCommand>? goTo = null;
            foreach (var command in items)
            {
                if (command is null)
                {
                    menu.Items.Add(new MenuFlyoutSeparator());
                    continue;
                }
                if (command.Id.StartsWith("go-", StringComparison.Ordinal))
                {
                    if (goTo is null)
                    {
                        goTo = new List<AppCommand>();
                        var sub = new MenuFlyoutSubItem { Text = L10n.Get("Menu_GoToProject") };
                        AutomationProperties.SetAutomationId(sub, "menu-go-to-project");
                        menu.Items.Add(sub);
                    }
                    goTo.Add(command);
                    var holder = (MenuFlyoutSubItem)menu.Items[^1];
                    holder.Items.Add(Item(command with { Title = command.SubmenuTitle ?? command.Title }));
                    continue;
                }
                menu.Items.Add(Item(command));
            }
            bar.Items.Add(menu);
        }
    }

    private static MenuFlyoutItem Item(AppCommand command)
    {
        var item = new MenuFlyoutItem
        {
            Text = command.Title,
            IsEnabled = command.IsEnabled(),
            KeyboardAcceleratorTextOverride = command.ShortcutText,
        };
        if (command.Glyph is not null) item.Icon = new FontIcon { Glyph = command.Glyph, FontFamily = Ui.Icons };
        AutomationProperties.SetAutomationId(item, $"command-{command.Id}");
        item.Click += (_, _) =>
        {
            if (command.IsEnabled()) command.Run();
        };
        return item;
    }

    public static void RegisterShortcuts(Microsoft.UI.Xaml.UIElement root, MainWindow shell)
    {
        root.KeyboardAcceleratorPlacementMode = KeyboardAcceleratorPlacementMode.Hidden;
        root.KeyboardAccelerators.Clear();
        foreach (var command in All(shell).Where(command => command.HasShortcut))
        {
            var id = command.Id;
            foreach (var (key, modifiers) in command.AllShortcuts)
            {
                var accelerator = new KeyboardAccelerator { Key = key, Modifiers = modifiers };
                accelerator.Invoked += (_, e) =>
                {
                    var current = All(shell).FirstOrDefault(item => item.Id == id);
                    if (current is null || !current.IsEnabled()) return;
                    e.Handled = true;
                    current.Run();
                };
                root.KeyboardAccelerators.Add(accelerator);
            }
        }
    }
}
