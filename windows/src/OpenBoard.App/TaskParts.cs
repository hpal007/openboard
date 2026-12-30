using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using OpenBoard.Core;
using Windows.ApplicationModel.DataTransfer;

namespace OpenBoard.App;

public static class Parts
{
    public static FrameworkElement ProjectIcon(Project? project, double size = 16, bool dotWhenEmpty = false, Brush? foreground = null) =>
        ProjectIconGlyph(project?.Icon ?? "", project?.Color ?? "gray", size, dotWhenEmpty, foreground);

    public static FrameworkElement ProjectIconGlyph(string icon, string colorToken = "gray", double size = 16, bool dotWhenEmpty = false, Brush? foreground = null)
    {
        if (icon.Length == 0 && dotWhenEmpty) return Ui.Dot(Ui.Token(colorToken), size * 0.5).Center();
        if (ProjectIcons.IsEmoji(icon))
        {
            return new TextBlock
            {
                Text = icon,
                FontSize = size * 0.95,
                FontFamily = new FontFamily("Segoe UI Emoji"),
                VerticalAlignment = VerticalAlignment.Center,
                HorizontalAlignment = HorizontalAlignment.Center,
                LineHeight = size,
            };
        }
        if (ProjectIcons.VectorPath(icon) is { } svgPath)
        {
            var path = new Microsoft.UI.Xaml.Shapes.Path
            {
                Data = (Geometry)Microsoft.UI.Xaml.Markup.XamlBindingHelper.ConvertValue(typeof(Geometry), svgPath),
                Stroke = foreground ?? Ui.TextPrimary,
                StrokeThickness = 1.9,
                StrokeStartLineCap = PenLineCap.Round,
                StrokeEndLineCap = PenLineCap.Round,
                StrokeLineJoin = PenLineJoin.Round,
                Fill = Ui.Transparent,
            };
            var canvas = new Canvas { Width = 24, Height = 24 };
            canvas.Children.Add(path);
            return new Viewbox
            {
                Width = size,
                Height = size,
                Child = canvas,
                VerticalAlignment = VerticalAlignment.Center,
                HorizontalAlignment = HorizontalAlignment.Center,
            };
        }
        return Ui.Icon(ProjectIcons.Glyph(icon), size, foreground ?? Ui.TextPrimary).Center();
    }

    public static FrameworkElement StatusIcon(TaskStatus status, double size = 14) =>
        Ui.Icon(status.Glyph(), size, status.Color() is { } hex ? SymbolColor(hex) : Ui.TextSecondary).Tip(status.Title());

    public static FrameworkElement KindIcon(TaskKind kind, double size = 14) =>
        Ui.Icon(kind.Glyph(), size, SymbolColor(kind.Color())).Tip(kind.Title());

    private static Brush SymbolColor(string hex) =>
        Ui.Solid(Ui.IsDark ? Ui.Lighten(Ui.Hex(hex), 0.28) : Ui.Darken(Ui.Hex(hex), 0.12));

    public static FrameworkElement PriorityIcon(Priority priority, double size = 14, bool done = false)
    {
        if (priority == Priority.Urgent)
        {
            var badge = new Border
            {
                Width = size,
                Height = size,
                CornerRadius = new CornerRadius(3),
                Background = Ui.HexBrush(priority.UrgentBadgeHex(done)),
                Child = new TextBlock
                {
                    Text = "!",
                    FontSize = size * 0.8,
                    FontWeight = FontWeights.Bold,
                    Foreground = Ui.Solid(Microsoft.UI.Colors.White),
                    HorizontalAlignment = HorizontalAlignment.Center,
                    VerticalAlignment = VerticalAlignment.Center,
                    Margin = new Thickness(0, -2, 0, 0),
                },
                VerticalAlignment = VerticalAlignment.Center,
            };
            return badge.Tip(Priority.Urgent.Title());
        }
        var bars = new StackPanel { Orientation = Orientation.Horizontal, Spacing = size * 0.12, VerticalAlignment = VerticalAlignment.Center, Height = size };
        var filled = priority.Bars();
        var active = done ? Ui.TextTertiary : Ui.TextSecondary;
        for (var index = 0; index < 3; index++)
        {
            bars.Children.Add(new Rectangle
            {
                Width = size * 0.22,
                Height = size * (0.4 + 0.3 * index),
                RadiusX = 1,
                RadiusY = 1,
                VerticalAlignment = VerticalAlignment.Bottom,
                Fill = index < filled ? active : Ui.Divider,
            });
        }
        if (priority == Priority.None)
        {
            return new TextBlock { Text = "···", Foreground = Ui.TextTertiary, FontSize = size * 0.9, VerticalAlignment = VerticalAlignment.Center }.Tip(Priority.None.Title());
        }
        return bars.Tip(priority.Title());
    }

    public static Border Chip(UIElement? leading, string text, Brush? foreground = null, string? tip = null, double maxTextWidth = 152)
    {
        var label = Ui.Text(text, 11.5, null, foreground ?? Ui.TextSecondary);
        label.MaxWidth = maxTextWidth;
        var chip = new Border
        {
            BorderBrush = Ui.Divider,
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(4),
            Padding = new Thickness(5, 1, 5, 2),
            Child = Ui.Row(4, leading, label),
            VerticalAlignment = VerticalAlignment.Center,
        };
        chip.Tip(tip ?? text);
        return chip;
    }

    public static Border DueChip(string dueDate, bool isDone)
    {
        var overdue = !isDone && Day.IsOverdue(dueDate);
        var brush = overdue ? Ui.Critical : dueDate == Day.Today && !isDone ? Ui.Caution : Ui.TextSecondary;
        return Chip(Ui.Icon("", 11, brush), Day.Label(dueDate), brush, L10n.Get(overdue ? "Home_Overdue" : "Parts_DueDate"));
    }

    public static Border LabelChip(TaskLabel label) => Chip(Ui.Dot(Ui.Token(label.Color), 7), label.Name);

    /// Who holds a work item: the agent's name, in the caution color while it's blocked.
    public static Border AgentChip(TaskItem task)
    {
        var blocked = task.AgentSession == AgentSession.Blocked;
        var brush = blocked ? Ui.Caution : Ui.TextSecondary;
        return Chip(Ui.Icon(blocked ? "\uE7BA" : "\uE945", 11, brush), task.Agent, brush, L10n.Format("Parts_HeldByAgent", task.Agent, task.AgentSession.Title()));
    }

    public static Border ModuleChip(Module module) => Chip(Ui.Icon("", 11, Ui.TextSecondary), module.Name, tip: L10n.Get("Parts_Module"));

    public static Border BlockedChip() => Chip(Ui.Icon("", 11, Ui.Critical), L10n.Get("Parts_Blocked"), Ui.Critical, L10n.Get("Parts_BlockedTip"));

    public static FrameworkElement ProgressBar(double fraction, Brush tint, double height = 4)
    {
        var track = new Grid { Height = height, CornerRadius = new CornerRadius(height / 2), Background = Ui.Divider };
        track.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(Math.Max(0.0001, fraction), GridUnitType.Star) });
        track.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(Math.Max(0.0001, 1 - fraction), GridUnitType.Star) });
        var fill = new Border { Background = tint, CornerRadius = new CornerRadius(height / 2) };
        if (fraction > 0) track.Children.Add(fill);
        return track;
    }

    public static MenuFlyout ProjectMenu(MainWindow shell, Project project) =>
        Ui.LazyMenu(() => BuildProjectMenu(shell, project));

    private static MenuFlyout BuildProjectMenu(MainWindow shell, Project project)
    {
        var model = shell.Model;
        return Ui.Menu(
            Ui.Item(L10n.Get("Cmd_ChangeIcon"), () => model.ChangeIcon(project), "", "project-menu-icon"),
            Ui.Item(L10n.Get("Common_Rename"), () => model.BeginRename(project), "", "project-menu-rename"),
            Ui.Item(L10n.Get("Cmd_EditTheme"), () => model.EditTheme(project), "", "project-menu-theme"),
            Ui.Item(L10n.Get("Cmd_ProjectSettings"), () => model.ProjectBeingEdited = project, "", "project-menu-settings"),
            Ui.Item(L10n.Get("Cmd_GitRepository"), () => _ = GitDialogs.Repository(shell, project), "", "project-menu-repository"),
            Ui.Separator(),
            Ui.Item(L10n.Get("Cmd_NewModule"), () => model.NewModule(project), "", "project-menu-module"),
            Ui.Separator(),
            Ui.Item(L10n.Get("Cmd_ExportProject"), () => _ = DataTransfer.ExportProject(shell, project), "", "project-menu-export"),
            Ui.Item(L10n.Get("Cmd_ArchivedWorkItems"), () => model.ArchiveProjectId = project.Id, "", "project-menu-archived"),
            Ui.Item(L10n.Get("Cmd_ManageProjects"), () => model.IsManagingProjects = true, "", "project-menu-manage"),
            Ui.Separator(),
            Ui.Item(L10n.Get("Cmd_ArchiveProject"), () => model.ArchiveProject(project), "", "project-menu-archive"),
            Ui.Item(L10n.Get("Cmd_DeleteProject"), () => model.ProjectPendingDeletion = project, "", "project-menu-delete"));
    }

    public static MenuFlyout TaskMenu(MainWindow shell, TaskItem task) =>
        Ui.LazyMenu(() => BuildTaskMenu(shell, task));

    private static MenuFlyout BuildTaskMenu(MainWindow shell, TaskItem task)
    {
        var model = shell.Model;
        var lanes = model.LanesFor(task.ProjectId);
        var status = Ui.Submenu(L10n.Get("Parts_Status"), "", lanes.Select(lane =>
            (MenuFlyoutItemBase)Ui.Radio(lane.Name, $"lane-{task.Id}", lane.Id == task.LaneId, () => model.MoveTask(task.Id, lane, 0))).ToArray());
        var priority = Ui.Submenu(L10n.Get("Parts_Priority"), "", Names.Priorities.Select(value =>
            (MenuFlyoutItemBase)Ui.Radio(value.Title(), $"priority-{task.Id}", value == task.Priority, () => model.SetPriority(value, task))).ToArray());
        var kind = Ui.Submenu(L10n.Get("Parts_Type"), "", Names.Kinds.Select(value =>
            (MenuFlyoutItemBase)Ui.Radio(value.Title(), $"kind-{task.Id}", value == task.Kind, () => model.Save(task with { Kind = value }, task))).ToArray());
        var labels = model.LabelsFor(task.ProjectId);
        var labelMenu = labels.Count == 0 ? null : Ui.Submenu(L10n.Get("Parts_Labels"), "", labels.Select(label =>
            (MenuFlyoutItemBase)Ui.Toggle(label.Name, task.LabelIds.Contains(label.Id), _ => model.ToggleLabel(label, task))).ToArray());
        var pinned = model.IsPinned(PinKind.Task, task.Id, task.ProjectId);
        return Ui.Menu(
            Ui.Item(L10n.Get("Common_OpenEllipsis"), () => model.OpenInSheet(task), "", "task-menu-open"),
            Ui.Item(L10n.Get("Cmd_AddLink"), () => model.TaskAddingLink = task, "", "task-menu-add-link"),
            Ui.Item(L10n.Get("Common_Rename"), () =>
            {
                model.SelectedTaskId = task.Id;
                model.RenamingTaskId = task.Id;
            }, "", "task-menu-rename"),
            Ui.Item(L10n.Get("Parts_CopyId"), () =>
            {
                var package = new DataPackage();
                package.SetText(model.Identifier(task));
                Clipboard.SetContent(package);
            }, "", "task-menu-copy-id"),
            Ui.Separator(),
            status, priority, kind, labelMenu,
            Ui.Separator(),
            Ui.Item(L10n.Get(pinned ? "Parts_UnpinFromSidebar" : "Parts_PinToSidebar"), () =>
            {
                if (pinned) model.Unpin(PinKind.Task, task.Id); else model.PinItem(PinKind.Task, task.Id);
            }, pinned ? "" : "", "task-menu-pin"),
            task.AgentSession.Holds() ? Ui.Item(L10n.Format("Parts_ReleaseFrom", task.Agent), () => model.ReleaseTask(task), "\uE945", "task-menu-release") : null,
            Ui.Item(L10n.Get("Parts_Archive"), () => model.ArchiveTask(task), "", "task-menu-archive"),
            Ui.Item(L10n.Get("Cmd_DeleteTask"), () => model.RequestDelete(task), "", "task-menu-delete"));
    }

    public static MenuFlyout ModuleMenu(MainWindow shell, Module module) =>
        Ui.LazyMenu(() => BuildModuleMenu(shell, module));

    private static MenuFlyout BuildModuleMenu(MainWindow shell, Module module)
    {
        var model = shell.Model;
        var pinned = model.IsPinned(PinKind.Module, module.Id, module.ProjectId);
        return Ui.Menu(
            Ui.Item(L10n.Get("Project_ViewOnBoard"), () =>
            {
                model.Destination = Destination.Project(module.ProjectId);
                model.ShowWorkItems(module: module);
            }, ""),
            Ui.Item(L10n.Get("Common_EditEllipsis"), () => model.ModuleBeingEdited = module, ""),
            Ui.Item(L10n.Get(pinned ? "Parts_UnpinFromSidebar" : "Parts_PinToSidebar"), () =>
            {
                if (pinned) model.Unpin(PinKind.Module, module.Id); else model.PinItem(PinKind.Module, module.Id);
            }, pinned ? "" : ""),
            Ui.Separator(),
            Ui.Item("Archive Module", () => model.SetModuleArchived(module, true), id: "module-archive"),
            Ui.Item(L10n.Get("Common_DeleteEllipsis"), () => model.ModulePendingDeletion = module, ""));
    }

    public static MenuFlyout LabelMenu(MainWindow shell, TaskLabel label) =>
        Ui.LazyMenu(() => BuildLabelMenu(shell, label));

    private static MenuFlyout BuildLabelMenu(MainWindow shell, TaskLabel label)
    {
        var model = shell.Model;
        return Ui.Menu(
            Ui.Item("View on Board", () =>
            {
                model.Destination = Destination.Project(label.ProjectId);
                model.ShowWorkItems(label: label);
            }, "", "label-menu-view"),
            Ui.Item("Edit Labels…", () => model.ProjectBeingEdited = model.ProjectWithId(label.ProjectId), "", "label-menu-edit"),
            Ui.Separator(),
            Ui.Item("Delete Label…", () => model.LabelPendingDeletion = label, "", "label-menu-delete"));
    }

    public static (int Done, int Total, double Fraction, string Percent) Progress(IEnumerable<TaskItem> tasks)
    {
        var list = tasks.ToList();
        var done = list.Count(task => task.Status == TaskStatus.Done);
        var fraction = list.Count == 0 ? 0 : done / (double)list.Count;
        return (done, list.Count, fraction, L10n.Percent(fraction));
    }
}
