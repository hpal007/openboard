using System.Globalization;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using OpenBoard.Core;
using Windows.Foundation;
using Windows.System;

namespace OpenBoard.App;

public sealed class ProjectView
{
    private readonly MainWindow shell;
    private readonly Grid root = new();
    private readonly Grid header = new() { Padding = new Thickness(24, 14, 16, 12) };
    private readonly ContentControl content = new() { HorizontalContentAlignment = HorizontalAlignment.Stretch, VerticalContentAlignment = VerticalAlignment.Stretch };
    private readonly BoardView board;
    private readonly ScrollViewer scroll = new()
    {
        HorizontalScrollMode = ScrollMode.Disabled,
        HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
        HorizontalContentAlignment = HorizontalAlignment.Left,
    };
    private (string?, ProjectTab) lastPage;
    private Flyout? openFilter;
    private readonly FrameAnimation listDoneMotion = new();
    private DoneDisplay? lastListDoneDisplay;
    private string? lastListProjectId;
    private readonly ListRenameSession listRename = new();
    private TaskItem? activeRenameTask;
    private bool showingList;
    private readonly Dictionary<string, Action> listRowUpdaters = new(StringComparer.Ordinal);
    private string? listSelectedTaskId;

    public FrameworkElement Element => root;
    internal bool IsFilterOpen => openFilter is not null;
    internal void DismissFilters() => openFilter?.Hide();
    private AppModel Model => shell.Model;
    private AppSettings Settings => shell.Settings;

    private bool ShowsList => Model.ProjectTab == ProjectTab.WorkItems
        && Settings.Choice(SettingKey.WorkLayout, WorkLayout.Kanban) == WorkLayout.List;

    public bool TryUpdateSelection(string? taskId)
    {
        if (Model.ProjectTab != ProjectTab.WorkItems) return false;
        var layout = Settings.Choice(SettingKey.WorkLayout, WorkLayout.Kanban);
        if (layout == WorkLayout.Kanban)
        {
            if (!ReferenceEquals(content.Content, board.Element)) return false;
            board.UpdateSelection(taskId);
            return true;
        }
        if (!showingList || !ReferenceEquals(content.Content, scroll) || Model.RenamingTaskId is not null)
            return false;
        if (taskId is not null && !listRowUpdaters.ContainsKey(taskId)) return false;
        var previous = listSelectedTaskId;
        listSelectedTaskId = taskId;
        if (previous is not null && listRowUpdaters.TryGetValue(previous, out var prevUpdater)) prevUpdater();
        if (taskId is not null && listRowUpdaters.TryGetValue(taskId, out var nextUpdater)) nextUpdater();
        return true;
    }

    /// The rest of the page is built again by the next render; the board's own element stays.
    public void ApplyLanguage() => board.ApplyLanguage();

    private int headerTier;
    private int renderedHeaderTier;
    private bool headerRefreshSkipped;
    private readonly HeaderRenameState headerRename = new();
    private TextBox? activeTitleBox;
    private Project? activeRenameProject;
    private ContentControl? activeTitleHost;
    private TextBlock? activeTitleText;
    private bool iconPointerActive;

    public ProjectView(MainWindow shell)
    {
        this.shell = shell;
        board = new BoardView(shell);
        header.SizeChanged += (_, e) =>
        {
            var tier = HeaderTier(e.NewSize.Width);
            if (tier == headerTier) return;
            headerTier = tier;
            if (Model.SelectedProject is { } current && openFilter is null && !headerRename.IsRenaming && !iconPointerActive) RenderHeader(current);
        };
        scroll.SizeChanged += (_, e) =>
        {
            if (Model.ProjectTab == ProjectTab.Overview && scroll.Content is FrameworkElement overview)
                overview.Width = OverviewWidth(e.NewSize.Width);
        };
        // The rows are rebuilt when the selection changes, so the scroll view around them holds the focus.
        scroll.KeyDown += (_, e) =>
        {
            if (!ShowsList || !ListRenameSession.ShouldHandleDeleteKey(Model.RenamingTaskId, e.OriginalSource is TextBox or RichEditBox)) return;
            if (e.Key == VirtualKey.Delete && Model.SelectedTask is { } task)
            {
                Model.RequestDelete(task);
                e.Handled = true;
            }
            if (e.Key == VirtualKey.Escape && Model.SelectedTaskId is not null)
            {
                Model.SelectedTaskId = null;
                e.Handled = true;
            }
        };
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1) });
        root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        root.Children.Add(header);
        var divider = new Border { Background = Ui.Divider };
        Grid.SetRow(divider, 1);
        root.Children.Add(divider);
        Grid.SetRow(content, 2);
        root.Children.Add(content);
        root.Id("project-page");
        root.Unloaded += (_, _) =>
        {
            FlushListRenameOnLeave();
            FlushHeaderRenameOnLeave();
        };
    }

    private void FlushListRenameOnLeave()
    {
        if (!showingList) return;
        var pending = activeRenameTask;
        activeRenameTask = null;
        showingList = false;
        listRowUpdaters.Clear();
        listSelectedTaskId = null;
        listRename.LeaveList(Model, pending);
    }

    public void Render()
    {
        if (Model.SelectedProject is not { } project) return;
        ((Border)root.Children[1]).Background = Ui.Divider;
        var page = (project.Id, Model.ProjectTab);
        var keepScroll = page == lastPage;
        var isList = ShowsList;
        var leavingList = showingList && (!isList || !keepScroll);
        if (leavingList) FlushListRenameOnLeave();
        if (!keepScroll) openFilter?.Hide();
        if (!keepScroll) FlushHeaderRenameOnLeave();
        // Drawing the header again would drop a name being typed in it or cancel an active icon press.
        if (openFilter is null || !keepScroll)
        {
            if (headerRename.IsRenaming || iconPointerActive) headerRefreshSkipped = true;
            else RenderHeader(project);
        }
        lastPage = page;
        switch (Model.ProjectTab)
        {
            case ProjectTab.Overview:
                showingList = false;
                listRowUpdaters.Clear();
                Show(Overview(project), keepScroll);
                break;
            case ProjectTab.WorkItems:
                if (isList)
                {
                    listRename.BeginRebuild();
                    try
                    {
                        showingList = true;
                        Show(ListLayout(), keepScroll);
                    }
                    finally
                    {
                        listRename.EndRebuild();
                    }
                }
                else
                {
                    showingList = false;
                    listRowUpdaters.Clear();
                    content.Content = board.Element;
                    board.Render();
                }
                break;
            case ProjectTab.Modules:
                showingList = false;
                listRowUpdaters.Clear();
                Show(Modules(project), keepScroll);
                break;
            default:
                showingList = false;
                listRowUpdaters.Clear();
                Show(Labels(project), keepScroll);
                break;
        }
    }

    private void Show(FrameworkElement page, bool keepScroll)
    {
        var offset = keepScroll ? scroll.VerticalOffset : 0;
        scroll.Content = page;
        scroll.IsTabStop = ShowsList;
        content.Content = scroll;
        if (offset > 0) scroll.ChangeView(null, offset, null, true);
        else scroll.ChangeView(null, 0, null, true);
    }


    private static int HeaderTier(double width) => width <= 0 ? 0 : width < 480 ? 3 : width < 680 ? 2 : width < (L10n.IsPseudo ? 960 : 880) ? 1 : 0;

    private void ApplyHeaderRename(HeaderRenameOutcome outcome, Project project)
    {
        if (!headerRename.IsRenaming)
        {
            activeTitleBox = null;
            activeRenameProject = null;
            if (activeTitleHost is { } host && activeTitleText is { } label)
            {
                if (outcome.ShouldRename && outcome.NewName is { } updatedName) label.Text = updatedName;
                host.Content = label;
            }
        }
        if (outcome.ShouldRename && outcome.NewName is { } name)
        {
            Model.RenameProject(project, name);
            return;
        }
        if (outcome.ShouldRedraw && !iconPointerActive && Model.SelectedProject is { } current
            && (headerRefreshSkipped || (header.ActualWidth > 0 && HeaderTier(header.ActualWidth) != renderedHeaderTier)))
        {
            RenderHeader(current);
        }
    }

    private void FlushHeaderRenameOnLeave()
    {
        iconPointerActive = false;
        if (!headerRename.IsRenaming || activeRenameProject is not { } project) return;
        var draft = activeTitleBox?.Text ?? "";
        ApplyHeaderRename(headerRename.OnLeavePage(draft), project);
    }

    private TextBox HeaderTitleField(Project project, long generation)
    {
        var box = new TextBox
        {
            Text = project.Name,
            FontSize = 18,
            FontWeight = FontWeights.SemiBold,
            MinWidth = 0,
            HorizontalAlignment = HorizontalAlignment.Stretch,
            Margin = new Thickness(0, 0, 8, 0),
        }.Id("project-title-field", "Project name");
        activeTitleBox = box;
        activeRenameProject = project;
        var isComposing = Ui.TrackComposition(box);
        box.KeyDown += (_, e) =>
        {
            if (CompositionGuard.ShouldSuppressKey(isComposing(), e.Key is VirtualKey.Enter or VirtualKey.Escape))
            {
                e.Handled = true;
                return;
            }
            if (isComposing()) return;
            if (e.Key is not (VirtualKey.Enter or VirtualKey.Escape)) return;
            if (!headerRename.IsActive(generation, project.Id)) return;
            e.Handled = true;
            var outcome = e.Key == VirtualKey.Enter
                ? headerRename.Commit(generation, project.Id, box.Text)
                : headerRename.Cancel(generation, project.Id);
            ApplyHeaderRename(outcome, project);
        };
        box.LostFocus += (_, _) =>
        {
            if (!headerRename.IsActive(generation, project.Id)) return;
            ApplyHeaderRename(headerRename.OnLostFocus(generation, project.Id, box.Text), project);
        };
        box.Loaded += (_, _) =>
        {
            if (!headerRename.IsActive(generation, project.Id) || !ReferenceEquals(activeTitleBox, box)) return;
            box.Focus(FocusState.Programmatic);
            box.SelectAll();
        };
        return box;
    }

    private void RenderHeader(Project project)
    {
        headerRefreshSkipped = false;
        header.Children.Clear();
        header.ColumnDefinitions.Clear();
        header.RowDefinitions.Clear();
        var tab = Model.ProjectTab;
        var tier = header.ActualWidth > 0 ? HeaderTier(header.ActualWidth) : headerTier;
        renderedHeaderTier = tier;
        var compact = tier >= 1;
        var iconAdd = tier >= 2;
        var twoRow = tier >= 3 && tab == ProjectTab.WorkItems;

        header.Padding = new Thickness(twoRow ? 14 : compact ? 16 : 24, 12, twoRow ? 12 : 16, 12);
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        header.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        if (twoRow) header.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

        var titleHost = new ContentControl
        {
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            VerticalAlignment = VerticalAlignment.Center,
            MinWidth = 0,
        };
        var title = Ui.Text(project.Name, 20, FontWeights.SemiBold).Id("project-title").Margin(0, 0, 8, 0);
        title.TextTrimming = TextTrimming.CharacterEllipsis;
        title.MaxLines = 1;
        activeTitleHost = titleHost;
        activeTitleText = title;
        title.DoubleTapped += (_, e) =>
        {
            if (Model.SelectedProject is not { } current || current.Id != project.Id) return;
            e.Handled = true;
            var generation = headerRename.Begin(current.Id, current.Name);
            titleHost.Content = HeaderTitleField(current, generation);
        };
        titleHost.Content = headerRename.IsRenaming && headerRename.ProjectId == project.Id
            ? HeaderTitleField(project, headerRename.Generation)
            : title;

        var icon = new Button
        {
            Content = Parts.ProjectIcon(project, 18),
            Padding = new Thickness(4),
            Background = Ui.Transparent,
            BorderBrush = Ui.Transparent,
        }.Tip("Change icon").Id("project-icon");
        iconPointerActive = false;
        void FinishCancelledIconPress()
        {
            if (!iconPointerActive) return;
            iconPointerActive = false;
            if (!headerRename.IsRenaming && Model.SelectedProject is { } current) RenderHeader(current);
        }
        icon.AddHandler(UIElement.PointerPressedEvent, new PointerEventHandler((_, _) => iconPointerActive = true), true);
        icon.AddHandler(UIElement.PointerReleasedEvent, new PointerEventHandler((_, _) => iconPointerActive = false), true);
        icon.PointerCanceled += (_, _) => FinishCancelledIconPress();
        icon.PointerCaptureLost += (_, _) => FinishCancelledIconPress();
        icon.Click += (_, _) =>
        {
            iconPointerActive = false;
            if (headerRename.IsRenaming && activeRenameProject is { } pending && pending.Id == project.Id)
            {
                ApplyHeaderRename(headerRename.Commit(headerRename.Generation, pending.Id, activeTitleBox?.Text ?? ""), pending);
            }
            if (headerRefreshSkipped && !headerRename.IsRenaming && Model.SelectedProject is { } refreshed) RenderHeader(refreshed);
            if (Model.SelectedProject is { } current && current.Id == project.Id) Model.ChangeIcon(current);
        };
        var crumbs = Ui.Columns("auto,*,auto,auto",
            icon.Margin(-4, 0, 4, 0),
            titleHost,
            compact ? null : Ui.Icon(L10n.Chevron(), 10, Ui.TextTertiary).Margin(0, 0, 8, 0),
            compact ? null : Ui.Text(tab.Title(), 14, null, Ui.TextSecondary).Id("project-tab-title"));
        crumbs.VerticalAlignment = VerticalAlignment.Center;
        crumbs.Margin = new Thickness(0, 0, 10, 0);
        if (tab == ProjectTab.WorkItems && Model.ModuleFilter is { } moduleId && Model.Modules.FirstOrDefault(module => module.Id == moduleId) is { } scoped)
        {
            var clear = new Button
            {
                Content = Ui.Icon("", 10),
                Padding = new Thickness(4),
                Background = Ui.Transparent,
                BorderBrush = Ui.Transparent,
            }.Tip(L10n.Get("Project_ShowAllItemsTip")).Id("scope-clear");
            clear.Click += (_, _) => Model.ModuleFilter = null;
            var scopeRow = Ui.Columns("*,auto,auto",
                crumbs,
                Parts.Chip(Ui.Icon("", 11, Ui.TextSecondary), scoped.Name).Id("scope-chip").Margin(6, 0, 0, 0),
                clear.Margin(4, 0, 0, 0));
            scopeRow.VerticalAlignment = VerticalAlignment.Center;
            header.Children.Add(scopeRow);
        }
        else
        {
            header.Children.Add(crumbs);
        }

        var actions = Ui.Row(compact ? 6 : 8);
        actions.VerticalAlignment = VerticalAlignment.Center;
        switch (tab)
        {
            case ProjectTab.Overview:
                actions.Children.Add(Ui.Button(L10n.Get("Project_EditProject"), () => Model.ProjectBeingEdited = project, glyph: "").Id("overview-edit-project"));
                break;
            case ProjectTab.WorkItems:
                var addButton = iconAdd
                    ? new Button
                    {
                        Content = Ui.Icon("", 14),
                        Style = (Style)Application.Current.Resources["AccentButtonStyle"],
                        Padding = new Thickness(10, 6, 10, 6),
                    }
                    : Ui.Button(L10n.Get("Project_AddWorkItem"), () => Model.BeginNewTask(), accent: true, glyph: "");
                if (iconAdd) addButton.Click += (_, _) => Model.BeginNewTask();
                addButton.Tip(L10n.Get("Project_AddWorkItemTip")).Id("add-work-item", L10n.Get("Project_AddWorkItem"));

                if (twoRow)
                {
                    Grid.SetColumn(addButton, 1);
                    header.Children.Add(addButton);
                    actions.Children.Add(LayoutMenu(compact: true));
                    actions.Children.Add(FilterControls());
                    if (SettledDoneButton() is { } settledTwoRow) actions.Children.Add(settledTwoRow);
                    actions.Children.Add(DisplayMenu(compact: true));
                    actions.Margin = new Thickness(0, 8, 0, 0);
                    Grid.SetRow(actions, 1);
                    Grid.SetColumnSpan(actions, 2);
                    header.Children.Add(actions);
                    return;
                }

                actions.Children.Add(LayoutMenu(compact));
                actions.Children.Add(FilterControls());
                if (SettledDoneButton() is { } settled) actions.Children.Add(settled);
                actions.Children.Add(DisplayMenu(compact));
                actions.Children.Add(addButton);
                break;
            case ProjectTab.Modules:
                actions.Children.Add(Ui.Button(L10n.Get("Project_NewModule"), () => Model.IsCreatingModule = true, accent: true, glyph: "").Id("modules-new"));
                break;
            default:
                actions.Children.Add(Ui.Button(L10n.Get("Project_EditLabels"), () => Model.ProjectBeingEdited = project, accent: true, glyph: "").Id("labels-edit"));
                break;
        }
        Grid.SetColumn(actions, 1);
        header.Children.Add(actions);
    }

    private FrameworkElement LayoutMenu(bool compact = false)
    {
        var layout = Settings.Choice(SettingKey.WorkLayout, WorkLayout.Kanban);
        var content = compact
            ? (UIElement)Ui.Icon(layout.Glyph(), 14)
            : Ui.Row(8, Ui.Icon(layout.Glyph(), 14), Ui.Text(layout.Title()));
        var button = new DropDownButton { Content = content }.Tip(L10n.Get("Project_LayoutTip")).Id("layout-menu");
        button.Flyout = Ui.Menu(
            Ui.Radio(WorkLayout.Kanban.Title(), "layout", layout == WorkLayout.Kanban, () => Settings.Set(SettingKey.WorkLayout, WorkLayout.Kanban)),
            Ui.Radio(WorkLayout.List.Title(), "layout", layout == WorkLayout.List, () => Settings.Set(SettingKey.WorkLayout, WorkLayout.List)));
        return button;
    }

    private FrameworkElement FilterControls()
    {
        var bar = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 2, VerticalAlignment = VerticalAlignment.Center };
        bar.Children.Add(MultiFilter(L10n.Get("Parts_Type"), "\uE80A", "kind",
            Names.Kinds.Select(kind => (kind.Title(), kind)),
            () => Model.KindFilter, next => Model.KindFilter = next, enabled: true));
        bar.Children.Add(FilterDivider());
        bar.Children.Add(MultiFilter(L10n.Get("Parts_Priority"), "\uE904", "priority",
            Names.Priorities.Select(priority => (priority.Title(), priority)),
            () => Model.PriorityFilter, next => Model.PriorityFilter = next, enabled: true));
        bar.Children.Add(FilterDivider());
        bar.Children.Add(MultiFilter(L10n.Get("Parts_Labels"), "\uE8EC", "labels",
            Model.Labels.Select(label => (label.Name, label.Id)),
            () => Model.LabelFilter, next => Model.LabelFilter = next, enabled: Model.Labels.Count > 0, itemGroup: "label"));
        bar.Children.Add(FilterDivider());
        bar.Children.Add(ModuleFilterButton());

        return new Border
        {
            Child = bar,
            Padding = new Thickness(3, 2, 3, 2),
            CornerRadius = new CornerRadius(4),
            Background = Ui.CardBackground,
            BorderBrush = Ui.CardStroke,
            BorderThickness = new Thickness(1),
            VerticalAlignment = VerticalAlignment.Center,
        }.Id("filter-controls", L10n.Get("Project_FiltersAccessible"));
    }

    private static FrameworkElement FilterDivider() => new Border
    {
        Width = 1,
        Height = 16,
        Background = Ui.Divider,
        VerticalAlignment = VerticalAlignment.Center,
        Margin = new Thickness(1, 0, 1, 0),
    };

    private Button MultiFilter<T>(string title, string glyph, string id, IEnumerable<(string Title, T Value)> options,
        Func<HashSet<T>> currentSelection, Action<HashSet<T>> apply, bool enabled, string? itemGroup = null)
    {
        var group = itemGroup ?? id;
        var active = currentSelection().Count > 0;
        var button = FilterButton(title, glyph, id, active, enabled);
        if (!enabled) return button;

        var flyout = FilterFlyout();
        var list = Ui.Column(2);
        Button clear = null!;
        void SyncClear() => clear.IsEnabled = currentSelection().Count > 0;

        foreach (var (optionTitle, value) in options)
        {
            var check = new CheckBox { Content = optionTitle, IsChecked = currentSelection().Contains(value), MinHeight = 30 }
                .Id($"filter-{group}-{value?.ToString()?.ToLowerInvariant()}");
            check.Click += (_, _) =>
            {
                var selection = new HashSet<T>(currentSelection());
                if (check.IsChecked == true) selection.Add(value);
                else selection.Remove(value);
                apply(selection);
                SyncClear();
            };
            list.Children.Add(check);
        }

        clear = Ui.Button(L10n.Get("Project_ClearFilter"), () =>
        {
            apply(new HashSet<T>());
            flyout.Hide();
        }, glyph: "\uE894").Id($"filter-{id}-clear");
        clear.IsEnabled = active;

        var viewport = Ui.Scroll(list);
        viewport.MaxHeight = 320;
        var panel = Ui.Column(10, Ui.BodyStrong(title), viewport, new Border { Height = 1, Background = Ui.Divider }, clear);
        panel.Width = 220;
        flyout.Content = panel.Id($"filter-{id}-panel", L10n.Format("Project_FilterTitle", title));
        button.Flyout = flyout;
        return button;
    }

    private Button ModuleFilterButton()
    {
        var enabled = Model.Modules.Count > 0;
        var active = Model.ModuleFilter is not null;
        var button = FilterButton(L10n.Get("Parts_Module"), "\uE7B8", "module", active, enabled);
        if (!enabled) return button;

        var flyout = FilterFlyout();
        var list = Ui.Column(2);
        Button clear = null!;
        void SyncClear() => clear.IsEnabled = Model.ModuleFilter is not null;

        void AddOption(string label, string? moduleId, string optionId)
        {
            var radio = new RadioButton
            {
                Content = label,
                GroupName = "filter-module-group",
                IsChecked = Equals(Model.ModuleFilter, moduleId),
                MinHeight = 30,
            }.Id(optionId);
            radio.Click += (_, _) =>
            {
                Model.ModuleFilter = moduleId;
                SyncClear();
            };
            list.Children.Add(radio);
        }

        AddOption(L10n.Get("Project_AnyModule"), null, "filter-module-any");
        foreach (var module in Model.Modules) AddOption(module.Name, module.Id, $"filter-module-{module.Id}");

        clear = Ui.Button(L10n.Get("Project_ClearFilter"), () =>
        {
            Model.ModuleFilter = null;
            flyout.Hide();
        }, glyph: "\uE894").Id("filter-module-clear");
        clear.IsEnabled = active;

        var viewport = Ui.Scroll(list);
        viewport.MaxHeight = 320;
        var panel = Ui.Column(10, Ui.BodyStrong(L10n.Get("Parts_Module")), viewport, new Border { Height = 1, Background = Ui.Divider }, clear);
        panel.Width = 220;
        flyout.Content = panel.Id("filter-module-panel", L10n.Format("Project_FilterTitle", L10n.Get("Parts_Module")));
        button.Flyout = flyout;
        return button;
    }

    private static Button FilterButton(string title, string glyph, string id, bool active, bool enabled)
    {
        var icon = Ui.Icon(glyph, 13, active ? Ui.Accent : (enabled ? Ui.TextPrimary : Ui.TextTertiary));
        return new Button
        {
            Content = icon,
            Padding = new Thickness(8, 5, 8, 5),
            MinWidth = 30,
            MinHeight = 26,
            CornerRadius = new CornerRadius(3),
            BorderThickness = new Thickness(0),
            Background = active ? Ui.Solid(Ui.AccentColor with { A = 0x24 }) : Ui.Transparent,
            IsEnabled = enabled,
        }.Tip(L10n.Format("Project_FilterBy", title)).Id($"filter-{id}", L10n.Format("Project_FilterTitle", title));
    }

    private Flyout FilterFlyout()
    {
        var flyout = new Flyout { Placement = L10n.IsRtl ? FlyoutPlacementMode.BottomEdgeAlignedRight : FlyoutPlacementMode.BottomEdgeAlignedLeft, ShowMode = FlyoutShowMode.Standard };
        if (Ui.UsesTintedOverlays) flyout.FlyoutPresenterStyle = Ui.OverlayStyle<FlyoutPresenter>();
        flyout.Opening += (_, _) => openFilter = flyout;
        flyout.Closed += (_, _) =>
        {
            if (!ReferenceEquals(openFilter, flyout)) return;
            openFilter = null;
            shell.Invalidate();
        };
        return flyout;
    }

    private FrameworkElement? SettledDoneButton()
    {
        var doneDisplay = Settings.Choice(SettingKey.DoneDisplay, DoneDisplay.Expanded);
        if (doneDisplay != DoneDisplay.Hidden) return null;
        var doneLanes = Model.Lanes.Where(lane => lane.Status == TaskStatus.Done).ToList();
        if (doneLanes.Count == 0) return null;

        var cutoff = Settings.Choice(SettingKey.DoneWindow, DoneWindow.Month).CutoffMillis();
        var visible = doneLanes
            .SelectMany(lane => Model.VisibleTasks(lane, cutoff))
            .OrderByDescending(task => task.CompletedAt ?? 0)
            .ThenByDescending(task => task.Number)
            .ToList();
        var totalMatching = doneLanes.Sum(lane => Model.TasksIn(lane).Count(Model.MatchesFilters));
        var hiddenOlder = Math.Max(0, totalMatching - visible.Count);

        var badge = new Border
        {
            MinWidth = 18,
            Height = 18,
            CornerRadius = new CornerRadius(9),
            Background = Ui.SubtleTertiary,
            Padding = new Thickness(5, 0, 5, 0),
            Child = Ui.Text(L10n.Number(visible.Count), 11, FontWeights.SemiBold, Ui.TextSecondary).Center(),
        };
        var button = new Button
        {
            Content = Ui.Row(6, Parts.StatusIcon(TaskStatus.Done), badge),
            Padding = new Thickness(8, 5, 8, 5),
            CornerRadius = new CornerRadius(4),
            Background = Ui.CardBackground,
            BorderBrush = Ui.CardStroke,
            BorderThickness = new Thickness(1),
        }.Tip(L10n.Format("Board_BrowseHiddenDoneTip", visible.Count)).Id("settled-done-button", L10n.Format("Board_HiddenDoneAccessible", visible.Count));

        var flyout = FilterFlyout();
        flyout.Placement = FlyoutPlacementMode.BottomEdgeAlignedRight;

        var list = Ui.Column(2);
        if (visible.Count == 0)
        {
            list.Children.Add(Ui.Text(L10n.Get(Model.HasActiveFilters ? "Board_NoMatchingDone" : "Board_NoCompletedYet"), 13, null, Ui.TextSecondary).Margin(6, 8, 6, 8));
        }
        else
        {
            foreach (var task in visible)
            {
                var id = Model.Identifier(task);
                var title = Ui.Column(2,
                    Ui.Text(task.Title, 13, FontWeights.Medium, Ui.TextSecondary, wrap: true),
                    Ui.Caption(L10n.Ltr(id), Ui.TextTertiary));
                FrameworkElement? when = task.CompletedAt is { } completed
                    ? Ui.Caption(Day.Relative(completed), Ui.TextTertiary).Margin(8, 0, 0, 0)
                    : null;
                var row = OverviewLink(
                    Ui.Columns("auto,*,auto", Parts.KindIcon(task.Kind, 12).Margin(0, 0, 8, 0), title, when),
                    $"settled-task-{id}", $"{id} {task.Title}", () =>
                    {
                        flyout.Hide();
                        Model.SelectedTaskId = task.Id;
                    });
                row.DoubleTapped += (_, _) =>
                {
                    flyout.Hide();
                    Model.OpenInSheet(task);
                };
                row.ContextFlyout = Parts.TaskMenu(shell, task);
                list.Children.Add(row);
            }
        }
        if (hiddenOlder > 0)
        {
            var window = Settings.Choice(SettingKey.DoneWindow, DoneWindow.Month);
            list.Children.Add(Ui.Caption(L10n.Format("Board_OlderHidden", hiddenOlder, L10n.InsideSentence(window.Title())), Ui.TextTertiary).Margin(8, 6, 8, 4));
        }

        var viewport = Ui.Scroll(list);
        viewport.MaxHeight = 340;

        var footer = Ui.Row(6);
        footer.Children.Add(Ui.Button(L10n.Get("Board_Expand"), () =>
        {
            flyout.Hide();
            Settings.Set(SettingKey.DoneDisplay, DoneDisplay.Expanded);
        }).Id("settled-done-expand"));
        if (doneDisplay == DoneDisplay.Hidden)
        {
            footer.Children.Add(Ui.Button(L10n.Get("Board_CollapseToRail"), () =>
            {
                flyout.Hide();
                Settings.Set(SettingKey.DoneDisplay, DoneDisplay.Collapsed);
            }).Id("settled-done-collapse"));
        }
        else
        {
            footer.Children.Add(Ui.Button(L10n.Get("Board_Hide"), () =>
            {
                flyout.Hide();
                Settings.Set(SettingKey.DoneDisplay, DoneDisplay.Hidden);
            }).Id("settled-done-hide"));
        }

        var panel = Ui.Column(10,
            Ui.Columns("*,auto",
                Ui.BodyStrong(L10n.Format("Board_DoneCount", visible.Count)),
                Ui.Caption(doneDisplay.Title(), Ui.TextTertiary)),
            viewport,
            new Border { Height = 1, Background = Ui.Divider },
            footer);
        panel.Width = 340;
        flyout.Content = panel.Id("settled-done-panel", L10n.Get("Board_SettledDoneAccessible"));
        button.Flyout = flyout;
        return button;
    }

    private FrameworkElement DisplayMenu(bool compact = false)
    {
        var content = compact
            ? (UIElement)Ui.Icon("", 14)
            : Ui.Row(8, Ui.Icon("", 14), Ui.Text(L10n.Get("Project_Display")));
        var button = new DropDownButton { Content = content }.Tip(L10n.Get("Project_DisplayTip")).Id("display-menu");
        var density = Settings.Choice(SettingKey.Density, CardDensity.Comfortable);
        var doneDisplay = Settings.Choice(SettingKey.DoneDisplay, DoneDisplay.Expanded);
        var doneWindow = Settings.Choice(SettingKey.DoneWindow, DoneWindow.Month);
        var swimlanes = Settings.Choice(SettingKey.Swimlanes, SwimlaneGroup.None);
        var menu = Ui.Menu();
        menu.Items.Add(Ui.Header(L10n.Get("Settings_Section_ShowOnCards")));
        foreach (var (key, titleKey) in CardPropertyKeys) menu.Items.Add(Ui.Toggle(L10n.Get(titleKey), Settings.Bool(key), on => Settings.Set(key, on)));
        menu.Items.Add(Ui.Separator());
        menu.Items.Add(Ui.Toggle(L10n.Get("Project_BacklogColumn"), Settings.Bool(SettingKey.ShowBacklogColumn), on => Settings.Set(SettingKey.ShowBacklogColumn, on)));
        menu.Items.Add(Ui.Submenu(L10n.Get("Setting_DoneDisplay"), null,
            Ui.Radio(DoneDisplay.Expanded.Title(), "done-display", doneDisplay == DoneDisplay.Expanded, () => Settings.Set(SettingKey.DoneDisplay, DoneDisplay.Expanded)),
            Ui.Radio(DoneDisplay.Collapsed.Title(), "done-display", doneDisplay == DoneDisplay.Collapsed, () => Settings.Set(SettingKey.DoneDisplay, DoneDisplay.Collapsed)),
            Ui.Radio(DoneDisplay.Hidden.Title(), "done-display", doneDisplay == DoneDisplay.Hidden, () => Settings.Set(SettingKey.DoneDisplay, DoneDisplay.Hidden))));
        menu.Items.Add(Ui.Submenu(L10n.Get("Project_Density"), null,
            Ui.Radio(CardDensity.Comfortable.Title(), "density", density == CardDensity.Comfortable, () => Settings.Set(SettingKey.Density, CardDensity.Comfortable)),
            Ui.Radio(CardDensity.Compact.Title(), "density", density == CardDensity.Compact, () => Settings.Set(SettingKey.Density, CardDensity.Compact))));
        menu.Items.Add(Ui.Submenu(L10n.Get("Project_Swimlanes"), null,
            Ui.Radio(SwimlaneGroup.None.Title(), "swimlanes", swimlanes == SwimlaneGroup.None, () => Settings.Set(SettingKey.Swimlanes, SwimlaneGroup.None)),
            Ui.Radio(SwimlaneGroup.Module.Title(), "swimlanes", swimlanes == SwimlaneGroup.Module, () => Settings.Set(SettingKey.Swimlanes, SwimlaneGroup.Module)),
            Ui.Radio(SwimlaneGroup.Priority.Title(), "swimlanes", swimlanes == SwimlaneGroup.Priority, () => Settings.Set(SettingKey.Swimlanes, SwimlaneGroup.Priority)),
            Ui.Radio(SwimlaneGroup.Label.Title(), "swimlanes", swimlanes == SwimlaneGroup.Label, () => Settings.Set(SettingKey.Swimlanes, SwimlaneGroup.Label))));
        menu.Items.Add(Ui.Submenu(L10n.Get("Setting_DoneWindow"), null, new[] { DoneWindow.Week, DoneWindow.Month, DoneWindow.All }.Select(value =>
            (MenuFlyoutItemBase)Ui.Radio(value.Title(), "done-window", doneWindow == value, () => Settings.Set(SettingKey.DoneWindow, value))).ToArray()));
        button.Flyout = menu;
        return button;
    }

    private static readonly (string Key, string TitleKey)[] CardPropertyKeys =
    {
        (SettingKey.ShowTaskId, "Setting_ShowTaskId"),
        (SettingKey.ShowPriority, "Setting_ShowPriority"),
        (SettingKey.ShowDueDate, "Setting_ShowDueDate"),
        (SettingKey.ShowLabels, "Setting_ShowLabels"),
        (SettingKey.ShowModule, "Setting_ShowModule"),
    };


    private FrameworkElement Overview(Project project)
    {
        var tasks = Model.Tasks;
        var open = tasks.Where(task => task.Status != TaskStatus.Done).ToList();
        var due = open.Where(task => task.DueDate is not null)
            .OrderBy(task => task.DueDate, StringComparer.Ordinal).ToList();
        var overdue = due.Where(task => Day.IsOverdue(task.DueDate!)).ToList();
        var horizon = Day.DaysFromToday(7);
        var upcoming = due.Where(task => !Day.IsOverdue(task.DueDate!) &&
            string.CompareOrdinal(task.DueDate, horizon) <= 0).ToList();
        var complete = tasks.Where(task => task.Status == TaskStatus.Done)
            .OrderByDescending(task => task.CompletedAt ?? 0).ToList();

        var attention = Ui.Column(12, Ui.Subtitle(L10n.Get("Project_DueDates")),
            AttentionList(L10n.Get("Home_Overdue"), overdue, 4, Ui.Critical),
            AttentionList(L10n.Get("Project_Next7Days"), upcoming, 5, Ui.TextSecondary));
        if (overdue.Count == 0 && upcoming.Count == 0)
            attention.Children.Add(Ui.Text(L10n.Get("Project_NothingDue7Days"), 14, null, Ui.TextSecondary));

        var recent = Ui.Column(10, Ui.Subtitle(L10n.Get("Project_RecentlyCompleted")),
            AttentionList(null, complete, 4, Ui.TextSecondary));
        if (complete.Count == 0)
            recent.Children.Add(Ui.Text(L10n.Get("Project_NoCompletedWork"), 14, null, Ui.TextSecondary));

        var work = Ui.Column(24,
            Ui.Card(attention, 20, 12).Id("overview-due-soon", L10n.Get("Project_DueDates")),
            Ui.Card(recent, 20, 12).Id("overview-recently-done", L10n.Get("Project_RecentlyCompleted")));
        var summary = Ui.Column(16,
            ProgressSummary(tasks),
            ModuleSummary(),
            LabelSummary());

        var layout = new Grid { ColumnSpacing = 20, RowSpacing = 20 };
        layout.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(3, GridUnitType.Star) });
        layout.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(2, GridUnitType.Star) });
        layout.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        layout.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        layout.Children.Add(work);
        layout.Children.Add(summary);
        void Arrange(double width)
        {
            var stacked = width < 790;
            Grid.SetColumnSpan(work, stacked ? 2 : 1);
            Grid.SetColumn(summary, stacked ? 0 : 1);
            Grid.SetColumnSpan(summary, stacked ? 2 : 1);
            Grid.SetRow(summary, stacked ? 1 : 0);
        }
        Arrange(scroll.ActualWidth);
        layout.SizeChanged += (_, args) => Arrange(args.NewSize.Width);

        var content = new StackPanel
        {
            Spacing = 20,
            Padding = new Thickness(24, 24, 24, 32),
            Width = OverviewWidth(scroll.ActualWidth),
            HorizontalAlignment = HorizontalAlignment.Left,
        };
        if (!string.IsNullOrWhiteSpace(project.Notes))
            content.Children.Add(Ui.Text(project.Notes, 15, null, Ui.TextSecondary, wrap: true));
        var counts = Ui.Columns("*,*,*,*",
            Stat(L10n.Get("Overview_Open"), "open", open.Count), Stat(L10n.Get("Home_InProgress"), "in-progress", open.Count(t => t.Status == TaskStatus.Doing)),
            Stat(L10n.Get("Home_Overdue"), "overdue", overdue.Count, overdue.Count > 0 ? Ui.Critical : null), Stat(L10n.Get("Common_Done"), "done", complete.Count));
        counts.ColumnSpacing = 8;
        content.Children.Add(counts);
        content.Children.Add(layout);
        return content;
    }

    private static double OverviewWidth(double viewport) => Math.Min(1260, Math.Max(viewport, 0));

    private static Border Stat(string label, string id, int count, Microsoft.UI.Xaml.Media.Brush? tint = null) =>
        Ui.Card(Ui.Column(4, Ui.Text(label, 13, brush: Ui.TextSecondary, wrap: true),
            Ui.Text(count.ToString(CultureInfo.CurrentCulture), 24, FontWeights.SemiBold, tint ?? Ui.TextPrimary)), 12, 12)
            .Id($"overview-stat-{id}", $"{label}: {count}");

    private FrameworkElement ProgressSummary(IReadOnlyList<TaskItem> tasks)
    {
        var progress = Parts.Progress(tasks);
        var body = Ui.Column(12, Ui.Subtitle(L10n.Get("Project_Progress")),
            Ui.Text(L10n.Format("Project_CompleteRatio", L10n.Number(progress.Done), L10n.Number(progress.Total)), 17, FontWeights.SemiBold, wrap: true),
            Parts.ProgressBar(progress.Fraction, Ui.Accent, 6),
            Ui.Button(L10n.Get("Project_OpenBoard"), () => Model.ProjectTab = ProjectTab.WorkItems).Id("overview-open-board"));
        return Ui.Card(body, 20, 12).Id("overview-stats", L10n.Get("Project_ProgressAccessible"));
    }

    private FrameworkElement? AttentionList(string? heading, IReadOnlyList<TaskItem> tasks, int limit,
        Microsoft.UI.Xaml.Media.Brush tint)
    {
        if (tasks.Count == 0) return null;
        var rows = new StackPanel { Spacing = 2 };
        if (heading is not null)
            rows.Children.Add(Ui.Text(heading, 12, FontWeights.SemiBold, tint).Margin(8, 0, 0, 4));
        foreach (var task in tasks.Take(limit))
        {
            var id = Model.Identifier(task);
            var title = Ui.Column(2,
                Ui.Text(task.Title, 14, FontWeights.Medium, wrap: true),
                Ui.Caption(L10n.Ltr(id), Ui.TextSecondary));
            FrameworkElement? date = task.Status == TaskStatus.Done
                ? task.CompletedAt is { } completed ? Ui.Caption(Day.Relative(completed), Ui.TextSecondary) : null
                : task.DueDate is { } due ? Parts.DueChip(due, false) : null;
            var row = OverviewLink(
                Ui.Columns("auto,*,auto", Parts.KindIcon(task.Kind).Margin(0, 0, 10, 0), title, date?.Margin(10, 0, 0, 0)),
                $"overview-task-{id}", $"{id} {task.Title}", () => Model.Open(task));
            row.ContextFlyout = Parts.TaskMenu(shell, task);
            rows.Children.Add(row);
        }
        if (tasks.Count > limit)
            rows.Children.Add(Ui.Caption(L10n.Format("Project_MoreOnBoard", L10n.Number(tasks.Count - limit)), Ui.TextSecondary).Margin(8, 5, 0, 0));
        return rows;
    }

    private FrameworkElement? ModuleSummary()
    {
        if (Model.Modules.Count == 0) return null;
        var rows = Ui.Column(6, Ui.Subtitle(L10n.Get("Tab_Modules")));
        foreach (var module in Model.Modules)
        {
            var progress = Parts.Progress(Model.TasksInModule(module));
            rows.Children.Add(OverviewLink(Ui.Columns("auto,*,auto",
                Ui.Icon("", 15, Ui.TextSecondary).Margin(0, 0, 10, 0),
                Ui.Text(module.Name, 14, wrap: true),
                Ui.Caption(L10n.Ltr($"{progress.Done}/{progress.Total}"), Ui.TextSecondary)),
                $"progress-{module.Name}", $"{module.Name}, {L10n.Format("Project_CompleteRatio", progress.Done, progress.Total)}",
                () => Model.ShowWorkItems(module: module)));
        }
        return Ui.Card(rows, 20, 12).Id("overview-modules", L10n.Get("Tab_Modules"));
    }

    private FrameworkElement? LabelSummary()
    {
        if (Model.Labels.Count == 0) return null;
        var labels = new FlowPanel { Spacing = 6 };
        foreach (var label in Model.Labels)
        {
            var badge = OverviewLink(Ui.Row(7, Ui.Dot(Ui.Token(label.Color), 8), Ui.Caption(label.Name)),
                $"progress-{label.Name}", label.Name, () => Model.ShowWorkItems(label: label));
            badge.Background = Ui.SubtleSecondary;
            badge.HorizontalAlignment = HorizontalAlignment.Left;
            labels.Children.Add(badge);
        }
        return Ui.Card(Ui.Column(12, Ui.Subtitle(L10n.Get("Tab_Labels")), labels), 20, 12).Id("overview-labels", L10n.Get("Tab_Labels"));
    }

    private static Button OverviewLink(FrameworkElement content, string id, string name, Action action)
    {
        var button = new Button
        {
            Content = content,
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            Padding = new Thickness(8, 7, 8, 7),
            Background = Ui.Transparent,
            BorderThickness = new Thickness(0),
        }.Id(id, name);
        button.Click += (_, _) => action();
        return button;
    }

    private TextBox TitleField(TaskItem task)
    {
        var (generation, initialText, restoreSelection) = listRename.AttachEditor(task);
        activeRenameTask = task;
        var box = new TextBox
        {
            Text = initialText,
            MinWidth = 120,
            HorizontalAlignment = HorizontalAlignment.Stretch,
            Margin = new Thickness(0, -4, 8, -4),
        }.Id("row-rename", "Title");
        var isComposing = Ui.TrackComposition(box, () =>
            listRename.UpdateDraft(generation, task.Id, box.Text, box.SelectionStart, box.SelectionLength));
        box.TextChanged += (_, _) =>
        {
            if (!isComposing())
                listRename.UpdateDraft(generation, task.Id, box.Text, box.SelectionStart, box.SelectionLength);
        };
        box.SelectionChanged += (_, _) =>
        {
            if (!isComposing())
                listRename.UpdateDraft(generation, task.Id, box.Text, box.SelectionStart, box.SelectionLength);
        };
        box.KeyDown += (_, e) =>
        {
            if (CompositionGuard.ShouldSuppressKey(isComposing(), e.Key is VirtualKey.Enter or VirtualKey.Escape))
            {
                e.Handled = true;
                return;
            }
            if (isComposing()) return;
            if (e.Key is not (VirtualKey.Enter or VirtualKey.Escape)) return;
            var handled = e.Key == VirtualKey.Enter
                ? listRename.Commit(generation, Model, task, box.Text)
                : listRename.Cancel(generation, Model, task.Id);
            if (handled)
            {
                activeRenameTask = null;
                e.Handled = true;
            }
        };
        box.LostFocus += (_, _) =>
        {
            if (listRename.Commit(generation, Model, task, box.Text, isBlur: true))
                activeRenameTask = null;
        };
        // The clicks that go to the text aren't clicks on the row.
        box.Tapped += (_, e) => e.Handled = true;
        box.DoubleTapped += (_, e) => e.Handled = true;
        box.Loaded += (_, _) =>
        {
            if (listRename.Generation != generation) return;
            box.Focus(FocusState.Programmatic);
            if (restoreSelection)
            {
                var start = Math.Clamp(listRename.SelectionStart, 0, box.Text.Length);
                var length = Math.Clamp(listRename.SelectionLength, 0, box.Text.Length - start);
                box.Select(start, length);
            }
            else
            {
                box.SelectAll();
            }
        };
        return box;
    }

    private FrameworkElement WorkItemRow(TaskItem task, bool interactive = true)
    {
        var selected = Model.SelectedTaskId == task.Id;
        var chips = Ui.Row(6);
        if (Model.IsBlocked(task.Id)) chips.Children.Add(Parts.BlockedChip());
        if (Model.ModuleOf(task) is { } module) chips.Children.Add(Parts.ModuleChip(module));
        foreach (var label in Model.LabelsOf(task)) chips.Children.Add(Parts.LabelChip(label));
        if (task.AgentSession.Holds()) chips.Children.Add(Parts.AgentChip(task));
        var layout = Settings.Choice(SettingKey.WorkLayout, WorkLayout.Kanban);
        FrameworkElement title;
        if (interactive && ListRenameSession.CanStart(Model.ProjectTab, layout) && Model.RenamingTaskId == task.Id) title = TitleField(task);
        else
        {
            title = Ui.Text(task.Title, 14, null, task.Status == TaskStatus.Done ? Ui.TextSecondary : Ui.TextPrimary);
            title.HorizontalAlignment = HorizontalAlignment.Left;
            if (interactive)
            {
                title.DoubleTapped += (_, e) =>
                {
                    if (ListRenameSession.TryBegin(Model, Model.ProjectTab, task, Settings.Choice(SettingKey.WorkLayout, WorkLayout.Kanban)))
                        e.Handled = true;
                };
            }
        }
        var grid = Ui.Columns("auto,auto,auto,*,auto,auto",
            Parts.PriorityIcon(task.Priority, 14, task.Status == TaskStatus.Done).Width(18).Margin(0, 0, 8, 0),
            Parts.KindIcon(task.Kind, 14).Margin(0, 0, 10, 0),
            Ui.Text(L10n.Ltr(Model.Identifier(task)), 12, FontWeights.Medium, Ui.TextSecondary).Width(64),
            Ui.Columns("auto,*", Parts.StatusIcon(task.Status).Margin(0, 0, 8, 0), title),
            chips,
            task.DueDate is { } due ? Parts.DueChip(due, task.Status == TaskStatus.Done).Margin(8, 0, 0, 0) : null);
        var row = new Border
        {
            Child = grid,
            Padding = new Thickness(10, 7, 10, 7),
            CornerRadius = new CornerRadius(4),
            Background = selected ? Ui.SubtleSecondary : Ui.Transparent,
        }.Id($"row-{Model.Identifier(task)}", task.Title);
        if (interactive && Model.ProjectTab == ProjectTab.WorkItems)
        {
            var hovered = false;
            void UpdateBackground()
            {
                var isSelected = Model.SelectedTaskId == task.Id;
                row.Background = hovered
                    ? (isSelected ? Ui.SubtleTertiary : Ui.SubtleSecondary)
                    : (isSelected ? Ui.SubtleSecondary : Ui.Transparent);
            }
            row.PointerEntered += (_, _) => { hovered = true; UpdateBackground(); };
            row.PointerExited += (_, _) => { hovered = false; UpdateBackground(); };
            listRowUpdaters[task.Id] = UpdateBackground;
        }
        else
        {
            SidebarView.Hover(row, selected);
        }
        row.Tapped += (_, _) =>
        {
            if (Model.ProjectTab == ProjectTab.WorkItems)
            {
                Model.SelectedTaskId = task.Id;
                scroll.Focus(FocusState.Programmatic);
            }
            else Model.Open(task);
        };
        row.DoubleTapped += (_, _) => Model.OpenInSheet(task);
        row.ContextFlyout = Parts.TaskMenu(shell, task);
        return row;
    }


    private FrameworkElement ListLayout()
    {
        listDoneMotion.Stop();
        listRowUpdaters.Clear();
        listSelectedTaskId = Model.SelectedTaskId;
        var visibleTaskIds = new HashSet<string>(StringComparer.Ordinal);
        var cutoff = Settings.Choice(SettingKey.DoneWindow, DoneWindow.Month).CutoffMillis();
        var doneDisplay = Settings.Choice(SettingKey.DoneDisplay, DoneDisplay.Expanded);
        var projectId = Model.SelectedProject?.Id;
        var previousDone = lastListDoneDisplay;
        var animateDone = Motion.Enabled
            && previousDone is not null
            && previousDone.Value != doneDisplay
            && lastListProjectId == projectId;
        lastListDoneDisplay = doneDisplay;
        lastListProjectId = projectId;

        var column = Ui.Column(4);
        column.Padding = new Thickness(16, 12, 16, 24);
        var hiddenDoneCount = 0;
        var hasHiddenDoneLane = false;
        var animatedPanels = new List<(Border Wrapper, StackPanel Rows, TranslateTransform Shift, RectangleGeometry Clip, double StartH, double EndH, bool RemoveOnEnd, List<(FrameworkElement Row, TranslateTransform Shift)> CascadeRows)>();
        var chevronRotations = new List<(RotateTransform Rotate, double FromAngle, double ToAngle)>();
        var measureWidth = Math.Max(scroll.ActualWidth - 32, 600);
        var maxAnimHeight = Math.Clamp(scroll.ActualHeight > 0 ? scroll.ActualHeight * 0.65 : 360, 220, 480);

        foreach (var lane in Model.Lanes)
        {
            var tasks = Model.VisibleTasks(lane, cutoff);
            if (lane.Status == TaskStatus.Done)
            {
                if (doneDisplay == DoneDisplay.Hidden)
                {
                    hasHiddenDoneLane = true;
                    hiddenDoneCount += tasks.Count;
                    continue;
                }
                var collapsed = doneDisplay == DoneDisplay.Collapsed;
                var addDone = Ui.IconButton("", L10n.Format("Project_AddWorkItemToLane", lane.Name), () => Model.BeginNewTask(lane), 12).Id($"list-add-{lane.Name}");
                var badge = new Border
                {
                    MinWidth = 22,
                    Height = 18,
                    CornerRadius = new CornerRadius(9),
                    Background = Ui.SubtleTertiary,
                    Padding = new Thickness(6, 0, 6, 0),
                    Child = Ui.Text(L10n.Number(tasks.Count), 11, FontWeights.SemiBold, Ui.TextSecondary).Center(),
                };
                var chevron = Ui.Icon(L10n.Chevron(forward: true), 10, Ui.TextSecondary);
                chevron.Width = 12;
                chevron.Height = 12;
                chevron.RenderTransformOrigin = new Point(0.5, 0.5);
                var expandedAngle = L10n.IsRtl ? -90.0 : 90.0;
                var chevronRotate = new RotateTransform { Angle = collapsed ? 0 : expandedAngle };
                chevron.RenderTransform = chevronRotate;
                if (animateDone && ((collapsed && previousDone == DoneDisplay.Expanded) || (!collapsed && previousDone == DoneDisplay.Collapsed)))
                {
                    var fromA = collapsed ? expandedAngle : 0.0;
                    var toA = collapsed ? 0.0 : expandedAngle;
                    chevronRotate.Angle = fromA;
                    chevronRotations.Add((chevronRotate, fromA, toA));
                }
                var titleText = Ui.Text(lane.Name, 14, FontWeights.SemiBold, collapsed ? Ui.TextSecondary : Ui.TextPrimary);
                var toggle = new Button
                {
                    Content = Ui.Row(8, chevron, Parts.StatusIcon(lane.Status), titleText, badge),
                    HorizontalAlignment = HorizontalAlignment.Stretch,
                    HorizontalContentAlignment = HorizontalAlignment.Left,
                    Background = Ui.Transparent,
                    BorderThickness = new Thickness(0),
                    CornerRadius = new CornerRadius(6),
                    Padding = new Thickness(12, 8, 10, 8),
                }.Tip(collapsed ? $"{L10n.Get("Board_Expand")} {lane.Name} ({L10n.Number(tasks.Count)})" : L10n.Format("Board_CollapseLaneTip", lane.Name))
                 .Id(collapsed ? $"list-lane-collapsed-{lane.Name}" : $"list-collapse-{lane.Name}",
                     collapsed ? $"{lane.Name} ({L10n.Get("Opt_DoneDisplay_Collapsed")}, {L10n.Number(tasks.Count)})" : L10n.Format("Board_CollapseLaneTip", lane.Name));
                toggle.Click += (_, _) => Settings.Set(SettingKey.DoneDisplay, collapsed ? DoneDisplay.Expanded : DoneDisplay.Collapsed);
                column.Children.Add(Ui.Columns("*,auto", toggle, addDone).Margin(0, 14, 4, 4).Id($"list-lane-{lane.Name}"));

                if (collapsed)
                {
                    if (animateDone && previousDone == DoneDisplay.Expanded && tasks.Count > 0)
                    {
                        var closingRows = Ui.Column(4);
                        foreach (var task in tasks.Take(8)) closingRows.Children.Add(WorkItemRow(task, interactive: false));
                        closingRows.Measure(new Size(measureWidth, double.PositiveInfinity));
                        var startH = Math.Min(closingRows.DesiredSize.Height, maxAnimHeight);
                        var shift = new TranslateTransform();
                        closingRows.RenderTransform = shift;
                        var clip = new RectangleGeometry { Rect = new Rect(0, 0, measureWidth + 200, startH) };
                        var wrapper = new Border
                        {
                            Child = closingRows,
                            Height = startH,
                            Clip = clip,
                            IsHitTestVisible = false,
                        };
                        column.Children.Add(wrapper);
                        animatedPanels.Add((wrapper, closingRows, shift, clip, startH, 0, true, new()));
                    }
                    continue;
                }
                if (animateDone && tasks.Count > 0)
                {
                    var doneRows = Ui.Column(4);
                    var cascadeRows = new List<(FrameworkElement Row, TranslateTransform Shift)>();
                    var idx = 0;
                    foreach (var task in tasks)
                    {
                        visibleTaskIds.Add(task.Id);
                        var rowEl = WorkItemRow(task);
                        if (idx < 7)
                        {
                            var rowShift = new TranslateTransform { Y = -10 };
                            rowEl.RenderTransform = rowShift;
                            rowEl.Opacity = 0;
                            cascadeRows.Add((rowEl, rowShift));
                        }
                        doneRows.Children.Add(rowEl);
                        idx++;
                    }
                    doneRows.Measure(new Size(measureWidth, double.PositiveInfinity));
                    var endH = Math.Min(doneRows.DesiredSize.Height, maxAnimHeight);
                    var shift = new TranslateTransform();
                    doneRows.RenderTransform = shift;
                    var clip = new RectangleGeometry { Rect = new Rect(0, 0, measureWidth + 200, 0) };
                    var wrapper = new Border
                    {
                        Child = doneRows,
                        Height = 0,
                        Clip = clip,
                    };
                    column.Children.Add(wrapper);
                    animatedPanels.Add((wrapper, doneRows, shift, clip, 0, endH, false, cascadeRows));
                }
                else
                {
                    foreach (var task in tasks)
                    {
                        visibleTaskIds.Add(task.Id);
                        column.Children.Add(WorkItemRow(task));
                    }
                }
                continue;
            }
            var add = Ui.IconButton("", L10n.Format("Project_AddWorkItemToLane", lane.Name), () => Model.BeginNewTask(lane), 12).Id($"list-add-{lane.Name}");
            column.Children.Add(Ui.Columns("auto,auto,auto,*,auto",
                Parts.StatusIcon(lane.Status).Margin(0, 0, 8, 0),
                Ui.Text(lane.Name, 14, FontWeights.SemiBold).Margin(0, 0, 8, 0),
                Ui.Caption(L10n.BadgeNumber(tasks.Count)),
                null,
                add).Margin(10, 14, 4, 4).Id($"list-lane-{lane.Name}"));
            foreach (var task in tasks)
            {
                visibleTaskIds.Add(task.Id);
                column.Children.Add(WorkItemRow(task));
            }
        }
        if (animatedPanels.Count > 0 || chevronRotations.Count > 0)
        {
            var clipWidth = Math.Max(measureWidth + 200, 1800);
            listDoneMotion.StartSpring(p =>
            {
                var clampedP = Math.Clamp(p, 0, 1);
                foreach (var rot in chevronRotations)
                {
                    rot.Rotate.Angle = rot.FromAngle + (rot.ToAngle - rot.FromAngle) * p;
                }
                foreach (var item in animatedPanels)
                {
                    var h = Math.Max(0, item.StartH + (item.EndH - item.StartH) * p);
                    item.Wrapper.Height = h;
                    item.Clip.Rect = new Rect(0, 0, clipWidth, h);
                    if (item.RemoveOnEnd)
                    {
                        item.Rows.Opacity = Math.Clamp(1 - clampedP * 1.15, 0, 1);
                        item.Shift.Y = -8 * clampedP;
                    }
                    else
                    {
                        for (var i = 0; i < item.CascadeRows.Count; i++)
                        {
                            var rp = Math.Clamp((clampedP - i * 0.045) / 0.58, 0, 1);
                            var eased = Motion.EaseOut(rp);
                            item.CascadeRows[i].Row.Opacity = eased;
                            item.CascadeRows[i].Shift.Y = -10 * (1 - eased);
                        }
                    }
                }
            }, () =>
            {
                foreach (var rot in chevronRotations) rot.Rotate.Angle = rot.ToAngle;
                foreach (var item in animatedPanels)
                {
                    if (item.RemoveOnEnd)
                    {
                        column.Children.Remove(item.Wrapper);
                    }
                    else
                    {
                        item.Wrapper.Height = double.NaN;
                        item.Wrapper.Clip = null;
                        item.Rows.Opacity = 1;
                        item.Rows.RenderTransform = null;
                        foreach (var (rowEl, _) in item.CascadeRows)
                        {
                            rowEl.Opacity = 1;
                            rowEl.RenderTransform = null;
                        }
                    }
                }
            }, response: 0.30, damping: 0.84);
        }
        if (hasHiddenDoneLane)
        {
            var showDone = new Button
            {
                Content = Ui.Row(8,
                    Parts.StatusIcon(TaskStatus.Done),
                    Ui.Caption(L10n.Format("Project_DoneHidden", L10n.Number(hiddenDoneCount)), Ui.TextSecondary)),
                Background = Ui.Transparent,
                BorderThickness = new Thickness(0),
                Padding = new Thickness(10, 6, 10, 6),
                Margin = new Thickness(0, 12, 0, 0),
                HorizontalAlignment = HorizontalAlignment.Left,
            }.Tip(L10n.Get("Project_ShowDoneLanes")).Id("list-show-done");
            showDone.Click += (_, _) => Settings.Set(SettingKey.DoneDisplay, DoneDisplay.Expanded);
            column.Children.Add(showDone);
        }
        if (listRename.ReconcileVisible(Model, visibleTaskIds)) activeRenameTask = null;
        return column.Id("list-layout", L10n.Get("Project_WorkItemListAccessible"));
    }


    private FrameworkElement Modules(Project project)
    {
        if (Model.Modules.Count == 0)
        {
            return Ui.Unavailable("", L10n.Get("Project_NoModulesTitle"), L10n.Get("Project_NoModulesMessage"),
                Ui.Button(L10n.Get("Project_NewModule"), () => Model.IsCreatingModule = true, accent: true)).Margin(0, 80, 0, 0);
        }
        var grid = new VariableSizedWrapGrid { Orientation = Orientation.Horizontal, ItemWidth = 300, ItemHeight = 220, Margin = new Thickness(24) };
        foreach (var module in Model.Modules.Where(module => !module.Archived))
        {
            var progress = Parts.Progress(Model.TasksInModule(module));
            var more = Ui.IconButton("", L10n.Get("Common_More"), () => { }, 14);
            more.Id($"module-menu-{module.Name}");
            more.Flyout = Parts.ModuleMenu(shell, module);
            var view = Ui.Button(L10n.Get("Project_ViewOnBoard"), () => Model.ShowWorkItems(module: module));
            view.HorizontalAlignment = HorizontalAlignment.Stretch;
            view.Id($"module-view-{module.Name}");
            var card = Ui.Card(Ui.Column(10,
                Ui.Columns("auto,*,auto", Ui.Icon("", 16, Ui.TextSecondary).Margin(0, 0, 8, 0), Ui.BodyStrong(module.Name), more),
                Ui.Text(module.Description.Length == 0 ? L10n.Get("Project_NoDescription") : module.Description, 13, null, Ui.TextSecondary, wrap: true).Height(38),
                Parts.ProgressBar(progress.Fraction, Ui.Accent),
                Ui.Columns("*,auto", Ui.Caption(L10n.Format("Project_DoneRatio", L10n.Number(progress.Done), L10n.Number(progress.Total))), Ui.Text(progress.Percent, 12, FontWeights.SemiBold)),
                view)).Margin(0, 0, 12, 12);
            card.HorizontalAlignment = HorizontalAlignment.Stretch;
            card.VerticalAlignment = VerticalAlignment.Stretch;
            card.Id($"module-card-{module.Name}", module.Name);
            card.ContextFlyout = Parts.ModuleMenu(shell, module);
            grid.Children.Add(card);
        }
        var archived = Model.Modules.Where(module => module.Archived).ToList();
        if (archived.Count == 0) return grid.Id("modules-page", L10n.Get("Project_ModulesAccessible"));
        var section = Ui.Column(8, Ui.Subtitle(L10n.Get("Dialog_Archived")));
        section.Margin = new Thickness(24, 0, 24, 24);
        foreach (var module in archived)
        {
            var restore = Ui.Button(L10n.Get("Common_Restore"), () => Model.SetModuleArchived(module, false))
                .Id($"module-restore-{module.Name}", $"{L10n.Get("Common_Restore")} {module.Name}");
            section.Children.Add(Ui.Card(Ui.Columns("*,auto", Ui.Text(module.Name, wrap: true), restore)));
        }
        return Ui.Column(0, grid.Children.Count > 0 ? grid : null, section).Id("modules-page", L10n.Get("Project_ModulesAccessible"));
    }


    private FrameworkElement Labels(Project project)
    {
        if (Model.Labels.Count == 0)
        {
            return Ui.Unavailable("", L10n.Get("Project_NoLabelsTitle"), L10n.Get("Project_NoLabelsMessage"),
                Ui.Button(L10n.Get("Project_AddLabels"), () => Model.ProjectBeingEdited = project, accent: true)).Margin(0, 80, 0, 0);
        }
        var grid = new VariableSizedWrapGrid { Orientation = Orientation.Horizontal, ItemWidth = 260, ItemHeight = 168, Margin = new Thickness(24) };
        foreach (var label in Model.Labels)
        {
            var tasks = Model.TasksWithLabel(label);
            var progress = Parts.Progress(tasks);
            var view = Ui.Button(L10n.Get("Project_ViewOnBoard"), () => Model.ShowWorkItems(label: label));
            view.HorizontalAlignment = HorizontalAlignment.Stretch;
            view.Id($"label-view-{label.Name}");
            var card = Ui.Card(Ui.Column(10,
                Ui.Columns("auto,*,auto", Ui.Dot(Ui.Token(label.Color), 10).Margin(0, 0, 8, 0), Ui.BodyStrong(label.Name),
                    Ui.Caption(L10n.Plural("Count_Item", tasks.Count))),
                Parts.ProgressBar(progress.Fraction, Ui.Solid(Ui.Token(label.Color))),
                Ui.Columns("*,auto", Ui.Caption(L10n.Format("Project_DoneRatio", L10n.Number(progress.Done), L10n.Number(progress.Total))), Ui.Text(progress.Percent, 12, FontWeights.SemiBold)),
                view)).Margin(0, 0, 12, 12);
            card.HorizontalAlignment = HorizontalAlignment.Stretch;
            card.VerticalAlignment = VerticalAlignment.Stretch;
            card.Id($"label-card-{label.Name}", label.Name);
            card.ContextFlyout = Parts.LabelMenu(shell, label);
            grid.Children.Add(card);
        }
        return grid.Id("labels-page", L10n.Get("Project_LabelsAccessible"));
    }
}
