using Microsoft.UI.Input;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using OpenBoard.Core;
using Windows.System;

namespace OpenBoard.App;

public sealed class SidebarView
{
    private readonly MainWindow shell;
    private readonly Grid host = new() { Background = Ui.Transparent };
    private readonly Grid root = new();
    private static readonly Windows.UI.ViewManagement.AccessibilitySettings Accessibility = new();
    private ThemeBackdrop? peekBackdrop;
    private bool floating;
    private readonly Grid pages = new();
    private readonly Grid spaceBar = new() { Height = 52 };
    private readonly StackPanel homeArea = new() { Margin = new Thickness(8, 4, 8, 4) };
    private readonly SolidColorBrush primaryInk = new();
    private readonly SolidColorBrush secondaryInk = new();
    private readonly SolidColorBrush tertiaryInk = new();
    private readonly SolidColorBrush subtleFill = new();
    private Flyout? openFlyout;
    private string? openFlyoutKey;
    private string? lastSidebarKey;

    public SidebarPager Pager { get; }
    public FrameworkElement Element => host;
    internal Brush PrimaryInk => primaryInk;
    internal Brush SecondaryInk => secondaryInk;
    private AppModel Model => shell.Model;

    public SidebarView(MainWindow shell)
    {
        this.shell = shell;
        Pager = new SidebarPager(shell, this);
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        root.Children.Add(homeArea);
        Grid.SetRow(pages, 1);
        pages.Clip = new RectangleGeometry();
        pages.SizeChanged += (_, e) =>
        {
            ((RectangleGeometry)pages.Clip).Rect = new Windows.Foundation.Rect(0, 0, e.NewSize.Width, e.NewSize.Height);
            Pager.Width = e.NewSize.Width;
        };
        pages.Background = Ui.Solid(Microsoft.UI.Colors.Transparent);
        pages.AddHandler(UIElement.PointerWheelChangedEvent, new PointerEventHandler((_, e) =>
        {
            if (!e.KeyModifiers.HasFlag(VirtualKeyModifiers.Shift)) Pager.OnWheel(e, pages);
        }), true);
        root.Children.Add(pages);
        Grid.SetRow(spaceBar, 2);
        root.Children.Add(spaceBar);
        host.Children.Add(root);
        root.Id("sidebar");
    }

    public void ShowAdjacent(int step) => Pager.ShowAdjacent(step);

    internal const double PeekGap = 8;

    internal void SetFloating(bool show, double pageInset)
    {
        // The board starts inside the window frame on the left and ends above it.
        if (show && (!floating || root.Margin.Bottom != PeekGap + pageInset))
            root.Margin = new Thickness(pageInset + PeekGap, PeekGap, PeekGap, pageInset + PeekGap);
        if (floating == show) return;
        floating = show;
        if (show)
        {
            root.CornerRadius = new CornerRadius(14);
            root.BorderThickness = new Thickness(1);
            root.Shadow = Accessibility.HighContrast ? null : new ThemeShadow();
            root.Translation = new System.Numerics.Vector3(0, 0, 24);
            UpdatePeekTheme();
        }
        else
        {
            if (peekBackdrop is not null) peekBackdrop.Element.Opacity = 0;
            root.Margin = new Thickness(0);
            root.CornerRadius = new CornerRadius(0);
            root.BorderThickness = new Thickness(0);
            root.Background = null;
            root.Shadow = null;
            root.Translation = System.Numerics.Vector3.Zero;
        }
    }

    private void UpdatePeekTheme()
    {
        if (!floating) return;
        if (Accessibility.HighContrast)
        {
            var colors = new Windows.UI.ViewManagement.UISettings();
            root.Background = Ui.Solid(colors.GetColorValue(Windows.UI.ViewManagement.UIColorType.Background));
            root.BorderBrush = Ui.Solid(colors.GetColorValue(Windows.UI.ViewManagement.UIColorType.Foreground));
            if (peekBackdrop is not null) root.Children.Remove(peekBackdrop.Element);
            peekBackdrop = null;
            return;
        }
        if (peekBackdrop is null)
        {
            peekBackdrop = new ThemeBackdrop(shell);
            Grid.SetRowSpan(peekBackdrop.Element, 3);
            root.Children.Insert(0, peekBackdrop.Element);
        }
        var dark = shell.Backdrop.SidebarIsDark();
        root.Background = Ui.HexBrush(dark ? "#202020" : "#F3F3F3");
        root.BorderBrush = Ui.CardStroke;
        peekBackdrop.Element.Opacity = 1;
        peekBackdrop.Blend = shell.Backdrop.Blend;
        peekBackdrop.Render();
    }

    public void ApplyTheme()
    {
        UpdatePeekTheme();
        var dark = shell.Backdrop.SidebarIsDark();
        root.RequestedTheme = dark ? ElementTheme.Dark : ElementTheme.Light;
        primaryInk.Color = dark ? Ui.Argb(0xFF, 0xFF, 0xFF, 0xFF) : Ui.Argb(0xE4, 0, 0, 0);
        secondaryInk.Color = dark ? Ui.Argb(0xC5, 0xFF, 0xFF, 0xFF) : Ui.Argb(0x9E, 0, 0, 0);
        tertiaryInk.Color = dark ? Ui.Argb(0x87, 0xFF, 0xFF, 0xFF) : Ui.Argb(0x72, 0, 0, 0);
        subtleFill.Color = dark ? Ui.Argb(0x0F, 0xFF, 0xFF, 0xFF) : Ui.Argb(0x09, 0, 0, 0);
        shell.UpdateChromeTheme();
    }

    public void Render()
    {
        var dark = shell.Backdrop.SidebarIsDark();
        var saved = Ui.IsDark;
        ApplyTheme();
        if (openFlyoutKey is not null && openFlyoutKey == RequestedFlyoutKey()) return;
        var sig = ComputeSignature(dark);
        if (sig is not null && sig == lastSidebarKey)
        {
            SyncFlyouts();
            return;
        }
        lastSidebarKey = sig;
        Ui.IsDark = dark;
        try
        {
            RenderHome();
            Pager.RenderPages(pages);
            RenderSpaceBar();
        }
        finally
        {
            Ui.IsDark = saved;
        }
        SyncFlyouts();
    }

    internal void RenderPagesOnly()
    {
        lastSidebarKey = null;
        var dark = shell.Backdrop.SidebarIsDark();
        var saved = Ui.IsDark;
        ApplyTheme();
        Ui.IsDark = dark;
        try
        {
            Pager.RenderPages(pages);
        }
        finally
        {
            Ui.IsDark = saved;
        }
    }

    private string? ComputeSignature(bool dark)
    {
        if (Model.ProjectDraft is not null) return null;
        var currentId = Pager.TargetId ?? Pager.CurrentId(Model);
        var folded = shell.Settings.String(SettingKey.FoldedSidebarSections);
        var showPlanning = shell.Settings.Bool(SettingKey.SidebarShowsPlanning);
        var parts = new System.Text.StringBuilder(256);
        parts.Append(dark).Append('|').Append(Ui.AccentColor).Append('|').Append(L10n.CurrentTag).Append('|').Append(Model.Destination).Append('|').Append(Model.ProjectTab)
            .Append('|').Append(currentId).Append('|').Append(Pager.AnchorId).Append('|').Append(Pager.NeighborId).Append('|').Append(Pager.Direction)
            .Append('|').Append(Model.RenamingProjectId)
            .Append('|').Append(folded).Append('|').Append(showPlanning)
            .Append('|').Append(Model.ModuleFilter).Append('|');
        foreach (var lf in Model.LabelFilter.OrderBy(id => id, StringComparer.Ordinal)) parts.Append(lf).Append(',');
        parts.Append('|');
        foreach (var p in Model.Projects)
        {
            parts.Append(p.Id).Append(':').Append(p.Key).Append(':').Append(p.Name).Append(':').Append(p.Icon).Append(':').Append(p.Color).Append(';');
        }
        if (currentId is not null && currentId != AppModel.DraftId)
        {
            foreach (var item in Model.PinnedItems(currentId))
            {
                var selected = item.Task is { } pinnedTask && Model.SelectedTaskId == pinnedTask.Id;
                var title = item.Task?.Title ?? item.Module?.Name ?? "";
                var kind = item.Task?.Kind.ToString() ?? "";
                parts.Append("P").Append(item.Pin.Id).Append(':').Append(title).Append(':').Append(kind).Append(selected ? '*' : '.');
            }
            foreach (var m in Model.ModulesFor(currentId)) parts.Append("M").Append(m.Archived).Append(m.Id).Append(':').Append(m.Name).Append(';');
            foreach (var l in Model.LabelsFor(currentId)) parts.Append("L").Append(l.Id).Append(':').Append(l.Name).Append(':').Append(l.Color).Append(';');
        }
        return parts.ToString();
    }

    private void RenderHome()
    {
        homeArea.Children.Clear();
        homeArea.Children.Add(NavItem("", L10n.Get("Cmd_Home"), Model.Destination.IsHome, () => Model.Destination = Destination.Home, "sidebar-home"));
    }

    private FrameworkElement NavItem(string glyph, string title, bool selected, Action click, string id, UIElement? trailing = null,
        FrameworkElement? icon = null)
    {
        var pill = new Border
        {
            Width = 3,
            Height = 16,
            CornerRadius = new CornerRadius(1.5),
            Background = Ui.Accent,
            Visibility = selected ? Visibility.Visible : Visibility.Collapsed,
            VerticalAlignment = VerticalAlignment.Center,
            HorizontalAlignment = HorizontalAlignment.Left,
        };
        var content = Ui.Columns("auto,*,auto",
            (UIElement?)icon ?? Ui.Icon(glyph, 16, primaryInk).Margin(0, 0, 12, 0),
            Ui.Text(title, 14, selected ? FontWeights.SemiBold : FontWeights.Normal, primaryInk),
            trailing);
        if (icon is not null) icon.Margin = new Thickness(0, 0, 12, 0);
        var grid = new Grid();
        grid.Children.Add(content);
        content.Margin = new Thickness(12, 0, 8, 0);
        grid.Children.Add(pill);
        var row = new Button
        {
            Content = grid,
            Height = 36,
            CornerRadius = new CornerRadius(4),
            Background = selected ? subtleFill : Ui.Transparent,
            Margin = new Thickness(0, 1, 0, 1),
            Padding = new Thickness(0),
            BorderThickness = new Thickness(0),
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
        };
        row.Click += (_, _) => click();
        row.Id(id, title);
        return row;
    }

    public static void Hover(Border row, bool selected)
    {
        row.PointerEntered += (_, _) => row.Background = selected ? Ui.SubtleTertiary : Ui.SubtleSecondary;
        row.PointerExited += (_, _) => row.Background = selected ? Ui.SubtleSecondary : Ui.Transparent;
    }


    public FrameworkElement Page(string? id)
    {
        if (id == AppModel.DraftId) return NewProjectPage.Build(shell);
        var project = id is null ? null : Model.ProjectWithId(id);
        if (project is null)
        {
            return Ui.Unavailable("", L10n.Get("Sidebar_NoProjectsTitle"), L10n.Get("Sidebar_NoProjectsMessage"),
                Ui.Button(L10n.Get("Home_NewProject"), Model.BeginNewProject, accent: true).Id("sidebar-new-project"));
        }
        var column = new StackPanel { Margin = new Thickness(8, 0, 8, 12) };
        column.Children.Add(Header(project));
        var isCurrent = Model.Destination.ProjectId == project.Id;
        foreach (var tab in ProjectTabs.All)
        {
            column.Children.Add(NavItem(tab.Glyph(), tab.Title(), isCurrent && Model.ProjectTab == tab, () =>
            {
                Model.Destination = Destination.Project(project.Id);
                Model.ProjectTab = tab;
            }, $"sidebar-tab-{AppSettings.RawValue(tab)}"));
        }
        var pinned = Model.PinnedItems(project.Id);
        if (pinned.Count > 0)
        {
            column.Children.Add(Section("pinned", L10n.Get("Sidebar_Pinned"), pinned.Select(item => PinnedRow(project, item)).ToList()));
        }
        if (shell.Settings.Bool(SettingKey.SidebarShowsPlanning))
        {
            var modules = Model.ModulesFor(project.Id).Where(module => !module.Archived).ToList();
            if (modules.Count > 0)
            {
                column.Children.Add(Section("modules", L10n.Get("Sidebar_Modules"), modules.Select(module =>
                {
                    var selected = isCurrent && Model.ProjectTab == ProjectTab.WorkItems && Model.ModuleFilter == module.Id;
                    var row = NavItem("", module.Name, selected, () =>
                    {
                        Model.Destination = Destination.Project(project.Id);
                        Model.ShowWorkItems(module: module);
                    }, $"sidebar-module-{module.Name}");
                    row.ContextFlyout = Parts.ModuleMenu(shell, module);
                    return row;
                }).ToList()));
            }
            var labels = Model.LabelsFor(project.Id);
            if (labels.Count > 0)
            {
                column.Children.Add(Section("labels", L10n.Get("Sidebar_Labels"), labels.Select(label =>
                {
                    var selected = isCurrent && Model.ProjectTab == ProjectTab.WorkItems && Model.LabelFilter.Count == 1 && Model.LabelFilter.Contains(label.Id);
                    var row = NavItem("", label.Name, selected, () =>
                    {
                        Model.Destination = Destination.Project(project.Id);
                        Model.ShowWorkItems(label: label);
                    }, $"sidebar-label-{label.Name}", icon: new Grid { Width = 16, Children = { Ui.Dot(Ui.Token(label.Color), 9).Center() } });
                    // Without its own menu a right-click falls through to the project's, and its Delete.
                    row.ContextFlyout = Parts.LabelMenu(shell, label);
                    return row;
                }).ToList()));
            }
        }
        var scroll = Ui.Scroll(column);
        scroll.ContextFlyout = Parts.ProjectMenu(shell, project);
        return scroll;
    }

    private FrameworkElement Header(Project project)
    {
        var icon = new Button
        {
            Content = Parts.ProjectIcon(project, 18, foreground: primaryInk),
            Width = 36,
            Height = 36,
            Padding = new Thickness(0),
            Background = Ui.Transparent,
            BorderBrush = Ui.Transparent,
        }.Tip(L10n.Get("Cmd_ChangeIcon").TrimEnd('…')).Id("sidebar-project-icon");
        icon.Click += (_, _) => Model.ChangeIcon(project);
        iconAnchors[project.Id] = icon;

        FrameworkElement name;
        if (Model.RenamingProjectId == project.Id)
        {
            var box = new TextBox { Text = project.Name, FontSize = 16, FontWeight = FontWeights.SemiBold, VerticalAlignment = VerticalAlignment.Center }.Id("sidebar-rename-project");
            var isComposing = Ui.TrackComposition(box);
            var done = false;
            void Commit()
            {
                if (done) return;
                done = true;
                var text = box.Text.Trim();
                if (text.Length > 0 && text != project.Name) Model.RenameProject(project, text);
                else Model.RenamingProjectId = null;
            }
            box.KeyDown += (_, e) =>
            {
                if (isComposing()) return;
                if (e.Key == VirtualKey.Enter) { Commit(); e.Handled = true; }
                if (e.Key == VirtualKey.Escape) { done = true; Model.RenamingProjectId = null; e.Handled = true; }
            };
            box.LostFocus += (_, _) => Commit();
            box.Loaded += (_, _) =>
            {
                box.Focus(FocusState.Programmatic);
                box.SelectAll();
            };
            name = box;
        }
        else
        {
            var title = Ui.Text(project.Name.Length == 0 ? L10n.Get("Sidebar_Untitled") : project.Name, 16, FontWeights.SemiBold, primaryInk).Id("sidebar-project-name");
            title.DoubleTapped += (_, _) => Model.BeginRename(project);
            name = title;
        }
        var more = Ui.IconButton("", L10n.Get("Sidebar_ProjectOptionsTip"), () => { }, 14).Id("sidebar-project-menu");
        more.Flyout = Parts.ProjectMenu(shell, project);
        var header = Ui.Columns("auto,*,auto", icon, name.Margin(6, 0, 4, 0), more);
        header.Margin = new Thickness(4, 8, 0, 8);
        header.ContextFlyout = Parts.ProjectMenu(shell, project);
        headerAnchors[project.Id] = header;
        return header;
    }

    public void RegisterDraftAnchors(FrameworkElement icon, FrameworkElement form)
    {
        iconAnchors[AppModel.DraftId] = icon;
        headerAnchors[AppModel.DraftId] = form;
    }

    private readonly Dictionary<string, FrameworkElement> iconAnchors = new();
    private readonly Dictionary<string, FrameworkElement> headerAnchors = new();
    private Button? listButton;

    private FrameworkElement PinnedRow(Project project, PinnedItem item)
    {
        FrameworkElement row;
        if (item.Task is { } task)
        {
            var selected = Model.SelectedTaskId == task.Id;
            row = NavItem("", task.Title, selected, () => Model.Open(task), $"sidebar-pin-{Model.Identifier(task)}",
                icon: Parts.KindIcon(task.Kind, 14).Width(16));
            row.ContextFlyout = Ui.Menu(
                Ui.Item(L10n.Get("Common_OpenEllipsis").TrimEnd('…'), () => Model.Open(task), ""),
                Ui.Item(L10n.Get("Parts_UnpinFromSidebar"), () => Model.Unpin(PinKind.Task, task.Id), ""),
                Ui.Separator(),
                Ui.Item(L10n.Get("Dialog_MoveUp"), () => Model.MovePin(item.Pin.Id, Index(project, item) - 1), ""),
                Ui.Item(L10n.Get("Dialog_MoveDown"), () => Model.MovePin(item.Pin.Id, Index(project, item) + 1), ""));
        }
        else
        {
            var module = item.Module!;
            row = NavItem("", module.Name, false, () =>
            {
                Model.Destination = Destination.Project(project.Id);
                Model.ShowWorkItems(module: module);
            }, $"sidebar-pin-module-{module.Name}");
            row.ContextFlyout = Ui.Menu(
                Ui.Item(L10n.Get("Project_ViewOnBoard"), () =>
                {
                    Model.Destination = Destination.Project(project.Id);
                    Model.ShowWorkItems(module: module);
                }, ""),
                Ui.Item(L10n.Get("Parts_UnpinFromSidebar"), () => Model.Unpin(PinKind.Module, module.Id), ""),
                Ui.Separator(),
                Ui.Item(L10n.Get("Dialog_MoveUp"), () => Model.MovePin(item.Pin.Id, Index(project, item) - 1), ""),
                Ui.Item(L10n.Get("Dialog_MoveDown"), () => Model.MovePin(item.Pin.Id, Index(project, item) + 1), ""));
        }
        row.CanDrag = true;
        row.AllowDrop = true;
        row.DragStarting += (_, e) =>
        {
            e.Data.SetText("pin:" + item.Pin.Id);
            e.Data.RequestedOperation = Windows.ApplicationModel.DataTransfer.DataPackageOperation.Move;
        };
        row.DragOver += (_, e) => e.AcceptedOperation = Windows.ApplicationModel.DataTransfer.DataPackageOperation.Move;
        row.Drop += async (_, e) =>
        {
            var text = await e.DataView.GetTextAsync();
            if (text.StartsWith("pin:", StringComparison.Ordinal)) Model.MovePin(text[4..], Index(project, item));
        };
        return row;
    }

    private int Index(Project project, PinnedItem item) =>
        Model.PinsFor(project.Id).ToList().FindIndex(pin => pin.Id == item.Pin.Id);

    private FrameworkElement Section(string key, string title, List<FrameworkElement> rows)
    {
        var folded = shell.Settings.String(SettingKey.FoldedSidebarSections).Split(',', StringSplitOptions.RemoveEmptyEntries).ToHashSet();
        var isFolded = folded.Contains(key);
        var chevron = Ui.Icon(isFolded ? L10n.Chevron() : "", 10, tertiaryInk);
        var header = new Border
        {
            Child = Ui.Columns("*,auto", Ui.Caption(title, secondaryInk), chevron).Margin(12, 0, 12, 0),
            Height = 32,
            Background = Ui.Transparent,
            CornerRadius = new CornerRadius(4),
            Margin = new Thickness(0, 12, 0, 0),
        }.Id($"sidebar-section-{key}", title);
        header.PointerEntered += (_, _) => header.Background = subtleFill;
        header.PointerExited += (_, _) => header.Background = Ui.Transparent;
        header.Tapped += (_, _) =>
        {
            if (!folded.Remove(key)) folded.Add(key);
            shell.Settings.Set(SettingKey.FoldedSidebarSections, string.Join(",", folded));
        };
        var column = Ui.Column(0, header);
        if (!isFolded) foreach (var row in rows) column.Children.Add(row);
        return column;
    }


    private void EnableProjectDrag(StackPanel dots, Button button, string projectId)
    {
        // Buttons capture the pointer for a click. Take over only after a horizontal drag.
        uint? pressed = null;
        double start = 0;
        Button? target = null;
        void Reset()
        {
            if (target is not null) target.BorderBrush = Ui.Transparent;
            target = null;
            pressed = null;
        }
        button.AddHandler(UIElement.PointerPressedEvent, new PointerEventHandler((_, e) =>
        {
            var point = e.GetCurrentPoint(dots);
            if (!point.Properties.IsLeftButtonPressed) return;
            pressed = point.PointerId;
            start = point.Position.X;
        }), true);
        button.AddHandler(UIElement.PointerMovedEvent, new PointerEventHandler((_, e) =>
        {
            if (pressed != e.Pointer.PointerId) return;
            var point = e.GetCurrentPoint(dots);
            if (!point.Properties.IsLeftButtonPressed) { Reset(); return; }
            if (target is null && !DotDrag.Starts(start, point.Position.X)) return;
            var buttons = dots.Children.OfType<Button>().ToList();
            var index = DotDrag.Target(buttons.Select(dot => ((double)dot.ActualOffset.X, dot.ActualWidth)).ToList(),
                dots.ActualHeight, point.Position.X, point.Position.Y);
            var next = index < 0 ? null : buttons[index];
            if (target == next) return;
            if (target is not null) target.BorderBrush = Ui.Transparent;
            target = next;
            if (target is not null && target != button) target.BorderBrush = primaryInk;
        }), true);
        button.AddHandler(UIElement.PointerReleasedEvent, new PointerEventHandler((_, e) =>
        {
            if (pressed != e.Pointer.PointerId) return;
            var drop = target;
            Reset();
            if (drop is null || drop == button) return;
            var index = dots.Children.IndexOf(drop);
            if (index >= 0) Model.MoveProject(projectId, index);
        }), true);
        button.PointerCanceled += (_, _) => Reset();
        // A release ends the capture too, so its own handler goes first.
        button.PointerCaptureLost += (_, _) => dots.DispatcherQueue.TryEnqueue(Reset);
    }

    private ulong? connectorGeneration;
    private bool needsAttention;

    public void PollConnectors()
    {
        try
        {
            var current = Model.Store.Hub("generation").GetUInt64();
            if (connectorGeneration == current) return;
            connectorGeneration = current;
            var attention = Model.Store.Hub("list").EnumerateArray().Any(info =>
                !string.IsNullOrEmpty(info.GetProperty("attention").GetString()));
            if (needsAttention == attention) return;
            needsAttention = attention;
            RenderSpaceBar();
        }
        catch (CoreException error) { Program.Log(error.Message); }
    }

    private void RenderSpaceBar()
    {
        spaceBar.Children.Clear();
        spaceBar.ColumnDefinitions.Clear();
        spaceBar.Padding = new Thickness(4, 2, 4, 6);
        spaceBar.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        spaceBar.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        spaceBar.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        listButton = Ui.IconButton("", L10n.Get("Sidebar_AllProjectsTip"), Model.ShowProjectList, 15).Id("spacebar-list");
        listButton.Foreground = secondaryInk;
        listButton.Margin = new Thickness(6, 0, 0, 0);
        listButton.VerticalAlignment = VerticalAlignment.Center;
        spaceBar.Children.Add(listButton);

        var dots = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
        var current = Pager.TargetId ?? Pager.CurrentId(Model);
        foreach (var project in Model.Projects)
        {
            var isCurrent = project.Id == current;
            var targetProject = project;
            FrameworkElement DotGraphic() => new Microsoft.UI.Xaml.Shapes.Ellipse
            {
                Width = 6,
                Height = 6,
                Fill = tertiaryInk,
                VerticalAlignment = VerticalAlignment.Center,
            };
            var content = isCurrent
                ? Parts.ProjectIcon(targetProject, 15, dotWhenEmpty: true, foreground: primaryInk)
                : DotGraphic();
            var button = new Button
            {
                Content = content,
                Width = 32,
                Height = 32,
                Padding = new Thickness(0),
                Background = isCurrent ? subtleFill : Ui.Transparent,
                BorderBrush = Ui.Transparent,
                CornerRadius = new CornerRadius(16),
            }.Tip(project.Name).Id($"spacebar-project-{project.Key}", project.Name);
            if (!isCurrent)
            {
                button.PointerEntered += (_, _) =>
                    button.Content = Parts.ProjectIcon(targetProject, 15, dotWhenEmpty: true, foreground: secondaryInk);
                button.PointerExited += (_, _) =>
                    button.Content = DotGraphic();
            }
            var id = project.Id;
            EnableProjectDrag(dots, button, id);
            button.Click += (_, _) => Pager.Show(id, Model);
            button.ContextFlyout = Parts.ProjectMenu(shell, project);
            dots.Children.Add(button);
        }
        var scroller = new ScrollViewer
        {
            Content = dots,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Hidden,
            HorizontalScrollMode = ScrollMode.Enabled,
            VerticalScrollMode = ScrollMode.Disabled,
            VerticalScrollBarVisibility = ScrollBarVisibility.Disabled,
            MaxWidth = 4 * 38 + 8,
            HorizontalAlignment = HorizontalAlignment.Center,
        };
        Grid.SetColumn(scroller, 1);
        spaceBar.Children.Add(scroller);
        var add = Ui.IconButton("", L10n.Get("Sidebar_NewProjectTip"), Model.BeginNewProject, 15).Id("spacebar-new-project");
        add.Foreground = secondaryInk;
        add.Margin = new Thickness(0, 0, 6, 0);
        add.VerticalAlignment = VerticalAlignment.Center;
        if (needsAttention)
        {
            spaceBar.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            var alert = Ui.IconButton("\uE7BA", "Connector needs attention",
                () => shell.OpenSettings(SettingsTab.Connectors), 16).Id("connector-attention");
            Grid.SetColumn(alert, 2);
            spaceBar.Children.Add(alert);
        }
        Grid.SetColumn(add, needsAttention ? 3 : 2);
        spaceBar.Children.Add(add);
        var index = Model.Projects.ToList().FindIndex(project => project.Id == current);
        if (index > 3) scroller.Loaded += (_, _) => scroller.ChangeView((index - 3) * 38, null, null, true);
    }


    private string? RequestedFlyoutKey()
    {
        if (Model.ThemeEditorProjectId is { } themeId) return "theme:" + themeId;
        if (Model.IconEditorProjectId is { } iconId) return "icon:" + iconId;
        return Model.IsShowingProjectList ? "list" : null;
    }

    private void SyncFlyouts()
    {
        var key = RequestedFlyoutKey();
        Func<(FrameworkElement Anchor, UIElement Content, FlyoutPlacementMode Placement)?>? build = null;
        if (Model.ThemeEditorProjectId is { } themeId)
        {
            build = () => headerAnchors.TryGetValue(themeId, out var anchor) && Model.ProjectWithId(themeId) is { } project
                ? (anchor, ThemeEditor.Build(shell, project), FlyoutPlacementMode.RightEdgeAlignedTop)
                : null;
        }
        else if (Model.IconEditorProjectId is { } iconId)
        {
            build = () => iconAnchors.TryGetValue(iconId, out var anchor) && Model.ProjectWithId(iconId) is { } project
                ? (anchor, IconPicker.Build(shell, project, icon => ApplyIcon(project.Id, icon)), FlyoutPlacementMode.RightEdgeAlignedTop)
                : null;
        }
        else if (Model.IsShowingProjectList && listButton is not null)
        {
            var anchor = listButton;
            build = () => (anchor, ProjectList.Build(shell), FlyoutPlacementMode.TopEdgeAlignedLeft);
        }
        if (key == openFlyoutKey) return;
        if (openFlyout is not null)
        {
            var closing = openFlyout;
            var closingKey = openFlyoutKey;
            openFlyout = null;
            openFlyoutKey = null;
            closing.Hide();
            if (closingKey?.StartsWith("theme:", StringComparison.Ordinal) == true)
                Model.SaveTheme(closingKey["theme:".Length..]);
        }
        if (key is null || build is null) return;
        var parts = build();
        if (parts is null) return;
        var (anchorElement, content, placement) = parts.Value;
        if (!anchorElement.IsLoaded)
        {
            anchorElement.Loaded += Retry;
            void Retry(object sender, RoutedEventArgs e)
            {
                anchorElement.Loaded -= Retry;
                SyncFlyouts();
            }
            return;
        }
        var flyout = new Flyout
        {
            Content = content, Placement = placement, ShowMode = FlyoutShowMode.Standard,
            ShouldConstrainToRootBounds = false,
        };
        flyout.FlyoutPresenterStyle = FlyoutStyle();
        var flyoutKey = key;
        flyout.Closed += (_, _) =>
        {
            if (openFlyoutKey != flyoutKey) return;
            openFlyout = null;
            openFlyoutKey = null;
            Closed(flyoutKey);
        };
        openFlyout = flyout;
        openFlyoutKey = key;
        flyout.ShowAt(anchorElement);
    }

    private static Style FlyoutStyle()
    {
        var style = new Style(typeof(FlyoutPresenter));
        style.Setters.Add(new Setter(FrameworkElement.MaxWidthProperty, 640.0));
        style.Setters.Add(new Setter(FrameworkElement.MaxHeightProperty, 720.0));
        style.Setters.Add(new Setter(Control.PaddingProperty, new Thickness(0)));
        style.Setters.Add(new Setter(Control.CornerRadiusProperty, new CornerRadius(8)));
        return style;
    }

    private void Closed(string key)
    {
        if (key.StartsWith("theme:", StringComparison.Ordinal))
        {
            var id = key["theme:".Length..];
            if (Model.ThemeEditorProjectId == id)
            {
                Model.SaveTheme(id);
                Model.ThemeEditorProjectId = null;
            }
        }
        else if (key.StartsWith("icon:", StringComparison.Ordinal))
        {
            if (Model.IconEditorProjectId == key["icon:".Length..]) Model.IconEditorProjectId = null;
        }
        else if (key == "list")
        {
            Model.IsShowingProjectList = false;
        }
    }

    private void ApplyIcon(string projectId, string icon)
    {
        if (projectId == AppModel.DraftId)
        {
            Model.EditDraft(draft => draft with { Icon = icon });
            return;
        }
        if (Model.ProjectWithId(projectId) is { } project) Model.UpdateProject(project with { Icon = icon });
    }
}

public sealed class SidebarPager : IPager
{
    private readonly MainWindow shell;
    private readonly SidebarView sidebar;
    private readonly TranslateTransform currentShift = new();
    private readonly TranslateTransform neighborShift = new();
    private string? anchorId;
    private string? neighborId;
    private double side = 1;
    private double offset;
    private string? pendingTarget;
    private bool landed;
    private readonly SpringAnimation slide = new();
    private bool committingSlide;
    private long lastShiftWheel;
    private int shiftDelta;
    private bool shiftCommitted;
    private double velocity;
    private long lastWheel;
    private DispatcherTimer? release;

    public double Width { get; set; } = 250;
    public int Direction => Math.Sign(side);
    public string? TargetId => pendingTarget;
    internal string? AnchorId => anchorId;
    internal string? NeighborId => neighborId;

    public SidebarPager(MainWindow shell, SidebarView sidebar)
    {
        this.shell = shell;
        this.sidebar = sidebar;
    }

    public string? CurrentId(AppModel model) => anchorId ?? (model.ProjectDraft is not null ? AppModel.DraftId : model.SpaceId);

    public void Hold(string? id) => anchorId = id;

    private static List<string> Ids(AppModel model, bool includeNewProject = false)
    {
        var ids = model.Projects.Select(project => project.Id).ToList();
        if (includeNewProject || model.ProjectDraft is not null) ids.Add(AppModel.DraftId);
        return ids;
    }

    public void Show(string id, AppModel model)
    {
        release?.Stop();
        FinishPending(model);
        var current = CurrentId(model);
        if (current is null || current == id)
        {
            model.LandPager(id);
            shell.Invalidate();
            return;
        }
        var ids = model.Projects.Select(project => project.Id).Append(AppModel.DraftId).ToList();
        var forward = ids.IndexOf(id) > ids.IndexOf(current);
        anchorId = current;
        neighborId = id;
        side = forward ? 1 : -1;
        offset = 0;
        pendingTarget = id;
        landed = true;
        model.LandPager(id);
        Animate(-side * Width, SpringParameters.Snappy);
        shell.Invalidate();
    }

    public void ShowAdjacent(int step)
    {
        var model = shell.Model;
        var ids = Ids(model);
        var current = pendingTarget ?? CurrentId(model);
        var index = current is null ? -1 : ids.IndexOf(current);
        if (index < 0 || index + step < 0 || index + step >= ids.Count) return;
        Show(ids[index + step], model);
    }

    public void FinishPending(AppModel model)
    {
        if (!slide.IsRunning && pendingTarget is null && anchorId is null) return;
        var target = pendingTarget;
        slide.Stop();
        if (target is not null && !landed) model.LandPager(target);
        Reset();
    }

    private void Reset()
    {
        anchorId = null;
        neighborId = null;
        pendingTarget = null;
        offset = 0;
        committingSlide = false;
        currentShift.X = 0;
        neighborShift.X = 0;
        shell.Backdrop.Blend = (null, 0);
    }

    public void RenderPages(Grid pages)
    {
        var model = shell.Model;
        var current = sidebar.Page(CurrentId(model));
        if (neighborId is null && pages.Children.Count == 1 && ReferenceEquals(pages.Children[0], current))
        {
            Apply();
            return;
        }
        pages.Children.Clear();
        current.RenderTransform = currentShift;
        pages.Children.Add(current);
        if (neighborId is not null)
        {
            var neighbor = sidebar.Page(neighborId);
            neighbor.RenderTransform = neighborShift;
            pages.Children.Add(neighbor);
        }
        Apply();
    }

    private void Apply()
    {
        currentShift.X = offset;
        neighborShift.X = offset + side * Width;
        var progress = Width > 0 ? Math.Min(1, Math.Abs(offset) / Width) : 0;
        var neighbor = neighborId is null ? null : shell.Model.ProjectWithId(neighborId);
        shell.Backdrop.Blend = (neighbor, neighborId is null ? 0 : progress);
        shell.Backdrop.Render();
        sidebar.ApplyTheme();
    }


    private void Animate(double target, SpringParameters spring, double? initialVelocity = null)
    {
        committingSlide = target != 0;
        slide.Snap(offset);
        slide.AnimateTo(target, spring, value =>
        {
            offset = value;
            Apply();
            if (!landed && pendingTarget is { } next && Width > 0 && Math.Abs(offset) >= Width * 0.85)
            {
                landed = true;
                shell.Model.LandPager(next);
            }
        }, () =>
        {
            var wasLanded = landed;
            Reset();
            if (wasLanded) sidebar.RenderPagesOnly();
            else shell.Invalidate();
        }, initialVelocity);
    }


    public void OnWheel(PointerRoutedEventArgs e, UIElement over)
    {
        var point = e.GetCurrentPoint(over);
        var shifted = e.KeyModifiers.HasFlag(VirtualKeyModifiers.Shift) ||
            InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Shift).HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down) ||
            InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.LeftShift).HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down) ||
            InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.RightShift).HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down);
        var horizontal = point.Properties.IsHorizontalMouseWheel;
        if ((!shifted && !horizontal) || !shell.Settings.Bool(SettingKey.SwipeBetweenProjects)) return;
        var delta = horizontal ? point.Properties.MouseWheelDelta : -point.Properties.MouseWheelDelta;
        if (delta == 0) return;
        e.Handled = true;
        var now = Environment.TickCount64;
        if (shifted || !Motion.Enabled)
        {
            if (now - lastShiftWheel >= 140) EndShiftScroll();
            lastShiftWheel = now;
            if (shiftCommitted) return;
            shiftDelta += delta;
            if (Math.Abs(shiftDelta) < 24) return;
            CommitShiftScroll(Math.Sign(shiftDelta));
            return;
        }

        var model = shell.Model;
        if (slide.IsRunning && committingSlide) return;
        var nextOffset = offset - delta * 0.65;
        var step = nextOffset <= 0 ? 1 : -1;
        if (anchorId is null || side != step)
        {
            var ids = Ids(model, includeNewProject: true);
            var current = CurrentId(model);
            var index = current is null ? -1 : ids.IndexOf(current);
            if (index < 0) return;
            var next = index + step;
            anchorId = current;
            side = step;
            neighborId = next >= 0 && next < ids.Count ? ids[next] : null;
            shell.Invalidate();
        }
        slide.Stop();
        var elapsed = Math.Clamp(now - lastWheel, 12, 120);
        lastWheel = now;
        var move = -delta * 0.65;
        velocity = move / elapsed;
        var limit = neighborId is null ? Width * 0.12 : Width;
        offset = Math.Clamp(offset + (neighborId is null ? move * 0.4 : move), -limit, limit);
        if (neighborId is not null && Math.Sign(offset) == Math.Sign(side)) offset = 0;
        Apply();
        release ??= new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(115) };
        release.Stop();
        release.Tick -= OnRelease;
        release.Tick += OnRelease;
        release.Start();
    }

    internal void EndShiftScroll()
    {
        shiftDelta = 0;
        shiftCommitted = false;
    }

    internal void CommitShiftScroll(int direction)
    {
        if (shiftCommitted) return;
        shiftCommitted = true;
        ShowAdjacent(direction);
    }

    private void OnRelease(object? sender, object e)
    {
        release?.Stop();
        var fraction = Width > 0 ? Math.Abs(offset) / Width : 0;
        var flick = Math.Abs(velocity) > 4 && Math.Sign(-velocity) == Math.Sign(side);
        var releaseVelocity = Math.Clamp(velocity * 1000, -3000, 3000);
        if (neighborId is not null && (fraction > 0.3 || flick))
        {
            pendingTarget = neighborId;
            landed = false;
            Animate(-side * Width, SpringParameters.Snappy, releaseVelocity);
        }
        else
        {
            pendingTarget = null;
            Animate(0, SpringParameters.Snappy, releaseVelocity);
        }
    }
}
