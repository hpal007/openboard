using System.Globalization;
using Microsoft.UI.Input;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Automation.Provider;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Animation;
using OpenBoard.Core;
using Windows.Foundation;
using Windows.System;

namespace OpenBoard.App;

public sealed class BoardView
{
    public const double LaneSpacing = 12;
    public const double MinLaneWidth = 240;
    public const double MaxLaneWidth = 380;
    public const double CollapsedLaneWidth = 44;
    private const double AddLaneWidth = 36;
    private const double EdgeZone = 64;
    private const double EdgeStep = 22;
    private static string NewTaskTooltip => L10n.Get("Board_NewTaskTip");
    private const int InitialCardWindow = 24;
    private const int CardWindowBatch = 20;

    private readonly MainWindow shell;
    private readonly Grid root = new() { Background = Ui.Solid(Microsoft.UI.Colors.Transparent) };
    private readonly ScrollViewer scroll = new()
    {
        HorizontalScrollMode = ScrollMode.Enabled,
        HorizontalScrollBarVisibility = ScrollBarVisibility.Auto,
        VerticalScrollMode = ScrollMode.Disabled,
        VerticalScrollBarVisibility = ScrollBarVisibility.Disabled,
    };
    private readonly StackPanel lanesPanel = new() { Orientation = Orientation.Horizontal, Spacing = LaneSpacing, Padding = new Thickness(16) };
    private readonly Dictionary<string, (Lane Lane, StackPanel Items, ScrollViewer Scroll, Border Column, bool Collapsed)> laneViews = new();
    private readonly Dictionary<string, List<WorkItemCard>> cardViews = new();
    private readonly List<(Lane Lane, SwimlaneRow Row, StackPanel Items, Border Cell, bool Collapsed)> swimlaneCells = new();
    private readonly List<(Lane Lane, FrameworkElement Column)> swimlaneHeaderColumns = new();
    private readonly HashSet<string> collapsedSwimlanes = new(StringComparer.Ordinal);
    private ScrollViewer? swimlaneVerticalScroll;
    private double swimlaneVerticalOffset;
    private readonly Dictionary<string, double> laneOffsets = new();
    private readonly Dictionary<string, int> laneRealizedCounts = new(StringComparer.Ordinal);
    private readonly Dictionary<string, (string Signature, Border Column, StackPanel Items, ScrollViewer Scroll)> cachedLanes = new(StringComparer.Ordinal);
    private string? renderedProjectId;
    private string? selectedCardId;

    private sealed record SwimlaneRow(
        string Key,
        string Title,
        SwimlaneGroup Mode,
        string? ValueId,
        Priority? PriorityValue,
        string? DotHex);
    private bool addingLane;
    private (Lane Lane, TextBox Box, Action MarkFinished)? inlineDraft;
    private Drag? drag;
    private readonly FrameAnimation landing = new();
    private readonly FrameAnimation doneMotion = new();
    private DoneDisplay? lastDoneDisplay;
    private string? lastDoneProjectId;
    private SwimlaneGroup? lastDoneSwimlanes;
    private bool rendering;

    public FrameworkElement Element => root;
    private AppModel Model => shell.Model;
    private AppSettings Settings => shell.Settings;

    public void ApplyLanguage() => root.Id("board", L10n.Get("Board_AccessibleName"));

    public BoardView(MainWindow shell)
    {
        this.shell = shell;
        scroll.Content = lanesPanel;
        root.Children.Add(scroll);
        ApplyLanguage();
        root.SizeChanged += (_, _) => FitLanes();
        root.Unloaded += (_, _) =>
        {
            doneMotion.Stop();
            LeaveProject();
        };
        root.AddHandler(UIElement.PointerMovedEvent, new PointerEventHandler((_, e) => MoveDrag(e)), true);
        root.AddHandler(UIElement.PointerReleasedEvent, new PointerEventHandler((_, e) => Release(e)), true);
        root.PointerCaptureLost += (_, e) => CaptureLost(e);
        root.Tapped += (_, e) =>
        {
            if (ReferenceEquals(e.OriginalSource, root) || ReferenceEquals(e.OriginalSource, lanesPanel) || ReferenceEquals(e.OriginalSource, scroll)) Model.SelectedTaskId = null;
        };
        root.IsTabStop = true;
        root.KeyDown += (_, e) =>
        {
            if (e.OriginalSource is TextBox) return;
            if (e.Key == VirtualKey.Delete && Model.SelectedTask is { } task)
            {
                Model.RequestDelete(task);
                e.Handled = true;
            }
            if (e.Key == VirtualKey.Escape)
            {
                Model.SelectedTaskId = null;
                e.Handled = true;
            }
        };
    }

    private DoneDisplay DoneMode => Settings.Choice(SettingKey.DoneDisplay, DoneDisplay.Expanded);

    private bool IsLaneCollapsed(Lane lane) => lane.Status == TaskStatus.Done && DoneMode == DoneDisplay.Collapsed;

    private List<Lane> Columns
    {
        get
        {
            var lanes = Settings.Bool(SettingKey.ShowBacklogColumn) ? Model.Lanes.ToList() : Model.BoardLanes;
            if (DoneMode == DoneDisplay.Hidden) lanes = lanes.Where(lane => lane.Status != TaskStatus.Done).ToList();
            return lanes;
        }
    }

    private double LaneWidth(IReadOnlyList<Lane> columns)
    {
        var collapsedCount = columns.Count(IsLaneCollapsed);
        var expandedCount = columns.Count - collapsedCount;
        var room = root.ActualWidth - lanesPanel.Padding.Left - lanesPanel.Padding.Right
            - LaneSpacing * columns.Count - AddLaneWidth - collapsedCount * CollapsedLaneWidth;
        var minimum = Model.IsFirstBoard && expandedCount == 4 && collapsedCount == 0 ? 170 : MinLaneWidth;
        return Math.Clamp(Math.Floor(room / Math.Max(1, expandedCount)), minimum, MaxLaneWidth);
    }

    private void FitLanes()
    {
        if (drag is not null || doneMotion.IsRunning) return;
        var columns = Columns;
        var width = LaneWidth(columns);
        foreach (var view in laneViews.Values) view.Column.Width = view.Collapsed ? CollapsedLaneWidth : width;
        foreach (var header in swimlaneHeaderColumns) header.Column.Width = IsLaneCollapsed(header.Lane) ? CollapsedLaneWidth : width;
        foreach (var cell in swimlaneCells) cell.Cell.Width = cell.Collapsed ? CollapsedLaneWidth : width;
        if (lanesPanel.Children.LastOrDefault() is TextBox entry) entry.Width = width;
    }

    public void Render()
    {
        if (drag is not null)
        {
            if (Model.SelectedProject?.Id == renderedProjectId) return;
            LeaveProject();
        }
        doneMotion.Stop();
        scroll.HorizontalScrollBarVisibility = ScrollBarVisibility.Auto;
        var previousWidths = new Dictionary<string, double>(StringComparer.Ordinal);
        foreach (var (id, view) in laneViews)
        {
            previousWidths[id] = double.IsNaN(view.Column.Width) ? view.Column.ActualWidth : view.Column.Width;
        }
        foreach (var (lane, col) in swimlaneHeaderColumns)
        {
            previousWidths[lane.Id] = double.IsNaN(col.Width) ? col.ActualWidth : col.Width;
        }
        var currentDone = DoneMode;
        var projectId = Model.SelectedProject?.Id;
        var swimlanes = Settings.Choice(SettingKey.Swimlanes, SwimlaneGroup.None);
        var previousDone = lastDoneDisplay;
        var animateDone = Motion.Enabled
            && previousDone is not null
            && previousDone.Value != currentDone
            && lastDoneProjectId == projectId
            && lastDoneSwimlanes == swimlanes
            && root.ActualWidth > 0;
        lastDoneDisplay = currentDone;
        lastDoneProjectId = projectId;
        lastDoneSwimlanes = swimlanes;

        rendering = true;
        try
        {
            if (projectId != renderedProjectId)
            {
                renderedProjectId = projectId;
                laneRealizedCounts.Clear();
                cachedLanes.Clear();
            }
            foreach (var (id, view) in laneViews)
            {
                if (!view.Collapsed) laneOffsets[id] = view.Scroll.VerticalOffset;
            }
            if (swimlaneVerticalScroll is not null) swimlaneVerticalOffset = swimlaneVerticalScroll.VerticalOffset;
            var horizontal = scroll.HorizontalOffset;
            laneViews.Clear();
            cardViews.Clear();
            selectedCardId = Model.SelectedTaskId;
            swimlaneCells.Clear();
            swimlaneHeaderColumns.Clear();
            swimlaneVerticalScroll = null;
            inlineDraft = null;
            lanesPanel.Children.Clear();
            var columns = Columns;
            var width = LaneWidth(columns);
            if (swimlanes == SwimlaneGroup.None)
            {
                scroll.Content = lanesPanel;
                var activeIds = new HashSet<string>(columns.Select(c => c.Id), StringComparer.Ordinal);
                foreach (var stale in cachedLanes.Keys.Where(id => !activeIds.Contains(id)).ToList()) cachedLanes.Remove(stale);
                foreach (var lane in columns) lanesPanel.Children.Add(LaneColumn(lane, width));
                lanesPanel.Children.Add(AddLaneColumn(width));
            }
            else
            {
                cachedLanes.Clear();
                scroll.Content = BuildSwimlanesBoard(columns, width, swimlanes);
            }
            if (animateDone)
            {
                StartDoneTransition(previousDone!.Value, currentDone, columns, width, swimlanes, previousWidths, horizontal);
            }
            else if (horizontal > 0)
            {
                scroll.ChangeView(horizontal, null, null, true);
            }
        }
        finally
        {
            rendering = false;
        }
    }

    private void StartDoneTransition(DoneDisplay from, DoneDisplay to, IReadOnlyList<Lane> columns, double targetExpandedWidth,
        SwimlaneGroup swimlanes, IReadOnlyDictionary<string, double> previousWidths, double startScrollX)
    {
        var response = to == DoneDisplay.Expanded ? 0.32 : 0.30;
        const double damping = 0.86;
        scroll.HorizontalScrollBarVisibility = ScrollBarVisibility.Hidden;
        if (swimlanes != SwimlaneGroup.None)
        {
            var headerSteps = swimlaneHeaderColumns.Select(item =>
            {
                var target = IsLaneCollapsed(item.Lane) ? CollapsedLaneWidth : targetExpandedWidth;
                var start = previousWidths.TryGetValue(item.Lane.Id, out var prev) && prev > 0 ? prev : 0;
                item.Column.Width = start;
                if (item.Lane.Status == TaskStatus.Done) item.Column.Opacity = from == DoneDisplay.Hidden ? 0 : 1;
                return (item.Lane, item.Column, Start: start, End: target);
            }).ToList();
            var cellSteps = swimlaneCells.Select(item =>
            {
                var target = item.Collapsed ? CollapsedLaneWidth : targetExpandedWidth;
                var start = previousWidths.TryGetValue(item.Lane.Id, out var prev) && prev > 0 ? prev : 0;
                item.Cell.Width = start;
                return (item.Lane, item.Cell, Start: start, End: target);
            }).ToList();
            doneMotion.StartSpring(p =>
            {
                foreach (var step in headerSteps)
                {
                    step.Column.Width = Math.Max(0, step.Start + (step.End - step.Start) * p);
                    if (step.Lane.Status == TaskStatus.Done && from == DoneDisplay.Hidden) step.Column.Opacity = Math.Clamp(p, 0, 1);
                }
                foreach (var step in cellSteps)
                {
                    step.Cell.Width = Math.Max(0, step.Start + (step.End - step.Start) * p);
                }
            }, () =>
            {
                scroll.HorizontalScrollBarVisibility = ScrollBarVisibility.Auto;
                FitLanes();
            }, response, damping);
            return;
        }

        var widthSteps = new List<(Border Column, double Start, double End, RectangleGeometry? Clip)>();
        var crossfades = new List<(Grid Host, FrameworkElement FadeIn, FrameworkElement? FadeOut, FrameworkElement? LockedContent, TranslateTransform? FadeOutShift, TranslateTransform? FadeInShift)>();

        foreach (var lane in columns)
        {
            if (!laneViews.TryGetValue(lane.Id, out var view)) continue;
            var target = view.Collapsed ? CollapsedLaneWidth : targetExpandedWidth;
            var start = previousWidths.TryGetValue(lane.Id, out var prev) && prev > 0 ? prev : 0;
            RectangleGeometry? clip = null;

            if (lane.Status == TaskStatus.Done && Math.Abs(start - target) > 1)
            {
                clip = new RectangleGeometry { Rect = new Rect(0, 0, Math.Max(0, start), Math.Max(root.ActualHeight, 1200)) };
                view.Column.Clip = clip;

                if (view.Column.Child is FrameworkElement liveChild)
                {
                    view.Column.Child = null;
                    var host = new Grid();
                    FrameworkElement? fadeOut = null;
                    FrameworkElement? locked = null;
                    TranslateTransform? fadeOutShift = null;
                    TranslateTransform? fadeInShift = null;

                    if (to == DoneDisplay.Collapsed && from == DoneDisplay.Expanded)
                    {
                        fadeOut = BuildDonePreview(lane, start);
                        fadeOut.IsHitTestVisible = false;
                        fadeOut.HorizontalAlignment = HorizontalAlignment.Left;
                        fadeOutShift = new TranslateTransform();
                        fadeOut.RenderTransform = fadeOutShift;

                        fadeInShift = new TranslateTransform { X = 6 };
                        liveChild.RenderTransform = fadeInShift;
                        liveChild.Opacity = 0;

                        host.Children.Add(fadeOut);
                        host.Children.Add(liveChild);
                    }
                    else if (to == DoneDisplay.Expanded)
                    {
                        locked = liveChild;
                        locked.Width = target;
                        locked.HorizontalAlignment = HorizontalAlignment.Left;
                        fadeInShift = new TranslateTransform { X = 10 };
                        locked.RenderTransform = fadeInShift;
                        locked.Opacity = 0;
                        host.Children.Add(locked);

                        if (from == DoneDisplay.Collapsed)
                        {
                            var cutoff = Settings.Choice(SettingKey.DoneWindow, DoneWindow.Month).CutoffMillis();
                            fadeOut = BuildCollapsedRailBody(lane, Model.VisibleTasks(lane, cutoff).Count);
                            fadeOut.Width = CollapsedLaneWidth;
                            fadeOut.HorizontalAlignment = HorizontalAlignment.Left;
                            fadeOut.IsHitTestVisible = false;
                            host.Children.Add(fadeOut);
                        }
                    }
                    else
                    {
                        liveChild.Opacity = 0;
                        host.Children.Add(liveChild);
                    }

                    view.Column.Child = host;
                    crossfades.Add((host, liveChild, fadeOut, locked, fadeOutShift, fadeInShift));
                }
            }

            view.Column.Width = start;
            widthSteps.Add((view.Column, start, target, clip));
        }

        var totalFinalWidth = columns.Sum(lane => IsLaneCollapsed(lane) ? CollapsedLaneWidth : targetExpandedWidth)
            + AddLaneWidth + LaneSpacing * columns.Count + lanesPanel.Padding.Left + lanesPanel.Padding.Right;
        var maxScrollX = Math.Max(0, totalFinalWidth - root.ActualWidth);
        double? targetScrollX = to == DoneDisplay.Expanded && maxScrollX > startScrollX
            ? maxScrollX
            : to != DoneDisplay.Expanded && startScrollX > 0
                ? Math.Min(startScrollX, maxScrollX)
                : null;

        doneMotion.StartSpring(p =>
        {
            var clampedP = Math.Clamp(p, 0, 1);
            var clipHeight = Math.Max(root.ActualHeight, 1200);
            foreach (var step in widthSteps)
            {
                var currentW = Math.Max(0, step.Start + (step.End - step.Start) * p);
                step.Column.Width = currentW;
                if (step.Clip is not null) step.Clip.Rect = new Rect(0, 0, currentW, clipHeight);
            }
            foreach (var cf in crossfades)
            {
                if (to == DoneDisplay.Collapsed)
                {
                    if (cf.FadeOut is not null) cf.FadeOut.Opacity = Math.Clamp(1 - clampedP / 0.42, 0, 1);
                    if (cf.FadeOutShift is not null) cf.FadeOutShift.X = 10 * Math.Min(1, clampedP / 0.5);
                    var railP = Math.Clamp((clampedP - 0.44) / 0.56, 0, 1);
                    cf.FadeIn.Opacity = railP;
                    if (cf.FadeInShift is not null) cf.FadeInShift.X = 6 * (1 - railP);
                }
                else
                {
                    if (cf.FadeOut is not null) cf.FadeOut.Opacity = Math.Clamp(1 - clampedP / 0.30, 0, 1);
                    var openP = Math.Clamp((clampedP - 0.28) / 0.72, 0, 1);
                    cf.FadeIn.Opacity = openP;
                    if (cf.FadeInShift is not null) cf.FadeInShift.X = 10 * (1 - openP);
                }
            }
            if (targetScrollX is { } endScroll)
            {
                scroll.ChangeView(Math.Max(0, startScrollX + (endScroll - startScrollX) * clampedP), null, null, true);
            }
        }, () =>
        {
            foreach (var step in widthSteps)
            {
                step.Column.Clip = null;
            }
            foreach (var cf in crossfades)
            {
                if (cf.FadeOut is not null) cf.Host.Children.Remove(cf.FadeOut);
                cf.FadeIn.Opacity = 1;
                cf.FadeIn.RenderTransform = null;
                if (cf.LockedContent is not null)
                {
                    cf.LockedContent.Width = double.NaN;
                    cf.LockedContent.HorizontalAlignment = HorizontalAlignment.Stretch;
                }
            }
            scroll.HorizontalScrollBarVisibility = ScrollBarVisibility.Auto;
            FitLanes();
        }, response, damping);
    }

    private FrameworkElement BuildDonePreview(Lane lane, double width)
    {
        var cutoff = Settings.Choice(SettingKey.DoneWindow, DoneWindow.Month).CutoffMillis();
        var tasks = Model.VisibleTasks(lane, cutoff);
        var density = Settings.Choice(SettingKey.Density, CardDensity.Comfortable);
        var items = new StackPanel { Spacing = density.Spacing(), Padding = new Thickness(8, 0, 8, 8) };
        foreach (var task in tasks.Take(6)) items.Children.Add(Card(task, isGhost: false, null, preview: true));
        var preview = Ui.Rows("auto,*", LaneHeader(lane, tasks.Count, preview: true), items);
        preview.Width = width;
        return preview;
    }


    private string LaneSignature(Lane lane, List<TaskItem> tasks, int hidden, CardDensity density, bool adding, bool onTop)
    {
        var sb = new System.Text.StringBuilder(256);
        sb.Append(lane.Id).Append('|').Append(lane.Name).Append('|').Append(lane.Status)
            .Append('|').Append(density).Append('|').Append(Settings.Choice(SettingKey.CardStyle, CardStyle.Glass))
            .Append('|').Append(Settings.Bool(SettingKey.ShowTaskId)).Append(Settings.Bool(SettingKey.ShowPriority))
            .Append(Settings.Bool(SettingKey.ShowDueDate)).Append(Settings.Bool(SettingKey.ShowLabels))
            .Append(Settings.Bool(SettingKey.ShowModule)).Append(Ui.IsDark).Append('|').Append(Ui.AccentColor)
            .Append('|').Append(adding).Append('|').Append(onTop).Append('|').Append(hidden)
            .Append('|').Append(Model.HasActiveFilters).Append('|').Append(Model.RenamingTaskId)
            .Append('|').Append(Model.SelectedTaskId).Append('|').Append(tasks.Count).Append(':');
        foreach (var task in tasks)
        {
            sb.Append(task.Id).Append(':').Append(task.Title).Append(':').Append(task.Kind).Append(':')
                .Append(task.Priority).Append(':').Append(task.DueDate).Append(':').Append(task.ModuleId).Append(':')
                .Append(task.Agent).Append(':').Append(task.AgentSession).Append(':').Append(Model.IsBlocked(task.Id)).Append(':')
                .Append(Model.SubtaskProgress(task)).Append(':');
            foreach (var labelId in task.LabelIds) sb.Append(labelId).Append(',');
            sb.Append(';');
        }
        return sb.ToString();
    }

    private FrameworkElement LaneColumn(Lane lane, double width)
    {
        if (IsLaneCollapsed(lane)) return CollapsedLaneColumn(lane);
        var cutoff = Settings.Choice(SettingKey.DoneWindow, DoneWindow.Month).CutoffMillis();
        var tasks = Model.VisibleTasks(lane, cutoff);
        var hidden = lane.Status == TaskStatus.Done ? Model.TasksIn(lane).Count(Model.MatchesFilters) - tasks.Count : 0;
        var density = Settings.Choice(SettingKey.Density, CardDensity.Comfortable);
        var spacing = density.Spacing();
        var adding = Model.AddingTaskInLaneId == lane.Id;
        var onTop = Settings.Choice(SettingKey.NewTaskPosition, NewTaskPosition.Bottom) == NewTaskPosition.Top;

        var signature = LaneSignature(lane, tasks, hidden, density, adding, onTop);
        if (!adding && cachedLanes.TryGetValue(lane.Id, out var cached) && cached.Signature == signature)
        {
            cached.Column.Width = width;
            laneViews[lane.Id] = (lane, cached.Items, cached.Scroll, cached.Column, false);
            foreach (var card in cached.Items.Children.OfType<WorkItemCard>())
            {
                if (card.Tag is not string id) continue;
                if (!cardViews.TryGetValue(id, out var list))
                {
                    list = new List<WorkItemCard>(1);
                    cardViews[id] = list;
                }
                list.Add(card);
            }
            return cached.Column;
        }

        var limit = laneRealizedCounts.TryGetValue(lane.Id, out var savedLimit) ? Math.Max(InitialCardWindow, savedLimit) : InitialCardWindow;
        var focusId = Model.RenamingTaskId ?? Model.SelectedTaskId;
        if (focusId is not null)
        {
            var focusIndex = tasks.FindIndex(t => t.Id == focusId);
            if (focusIndex >= limit) limit = focusIndex + 4;
        }
        var shown = Math.Min(tasks.Count, limit);
        laneRealizedCounts[lane.Id] = shown;

        var items = new StackPanel { Spacing = spacing, Padding = new Thickness(8, 0, 8, 8) };
        if (adding && onTop) items.Children.Add(NewTaskField(lane));
        for (var i = 0; i < shown; i++) items.Children.Add(Card(tasks[i]));
        Button? loadMore = null;
        if (shown < tasks.Count)
        {
            loadMore = new Button
            {
                Content = Ui.Text(L10n.Format("Board_ShowMore", L10n.Number(tasks.Count - shown)), 12, FontWeights.Medium, Ui.TextSecondary),
                Background = Ui.Transparent,
                BorderBrush = Ui.Transparent,
                HorizontalAlignment = HorizontalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Left,
                Padding = new Thickness(6, 4, 6, 4),
                Tag = "more",
            };
            items.Children.Add(loadMore);
        }
        if (adding && !onTop) items.Children.Add(NewTaskField(lane));
        var firstTask = Model.ShowFirstTaskAction && lane == Model.Lanes.FirstOrDefault(item => item.Status == TaskStatus.Todo);
        if (tasks.Count == 0 && !adding && !firstTask)
        {
            items.Children.Add(new Border
            {
                MinHeight = 64,
                CornerRadius = new CornerRadius(6),
                BorderBrush = Ui.Divider,
                BorderThickness = new Thickness(1),
                Child = Ui.Text(L10n.Get(Model.HasActiveFilters ? "Board_NoMatchingTasks" : "Board_DropTasksHere"), 13, null, Ui.TextTertiary).Center(),
                Tag = "empty",
            });
        }
        if (!adding)
        {
            var add = new Button
            {
                Content = Ui.Row(8, Ui.Icon("", 12, Ui.TextSecondary), Ui.Text(L10n.Get("Board_NewTask"), 12, FontWeights.Medium, Ui.TextSecondary)),
                Background = Ui.Transparent,
                BorderBrush = Ui.Transparent,
                HorizontalAlignment = HorizontalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Left,
                Padding = new Thickness(6, 4, 6, 4),
                AllowFocusOnInteraction = false,
                Tag = "add",
            }.Id($"lane-new-task-{lane.Name}", L10n.Format("Board_AddTaskToLane", lane.Name)).Tip(NewTaskTooltip);
            add.Click += (_, _) => ActivateLaneAdd(lane);
            if (firstTask)
            {
                add.Content = Ui.Row(8, Ui.Icon("", 14, Ui.AccentText), Ui.Text("Add your first task", 13, FontWeights.SemiBold, Ui.AccentText));
                add.MinHeight = 64;
                add.HorizontalContentAlignment = HorizontalAlignment.Center;
                add.BorderBrush = Ui.CardStroke;
                add.Background = Ui.CardBackground;
                add.Id("board-first-task", "Add your first task in To Do");
            }
            items.Children.Add(add);
        }
        if (hidden > 0)
        {
            var window = Settings.Choice(SettingKey.DoneWindow, DoneWindow.Month);
            items.Children.Add(Ui.Caption(L10n.Format("Board_OlderHidden", L10n.Number(hidden), window.Title()), Ui.TextTertiary).Margin(4, 0, 4, 0));
        }

        var laneScroll = new ScrollViewer
        {
            Content = items,
            VerticalScrollBarVisibility = ScrollBarVisibility.Hidden,
            HorizontalScrollMode = ScrollMode.Disabled,
        };
        if (loadMore is not null)
        {
            var realized = shown;
            void RealizeMore()
            {
                if (realized >= tasks.Count || loadMore is null) return;
                var insertAt = items.Children.IndexOf(loadMore);
                if (insertAt < 0) return;
                var nextEnd = Math.Min(tasks.Count, realized + CardWindowBatch);
                for (var i = realized; i < nextEnd; i++)
                {
                    items.Children.Insert(insertAt++, Card(tasks[i]));
                }
                realized = nextEnd;
                laneRealizedCounts[lane.Id] = realized;
                if (realized >= tasks.Count)
                {
                    items.Children.Remove(loadMore);
                    loadMore = null;
                }
                else
                {
                    loadMore.Content = Ui.Text(L10n.Format("Board_ShowMore", L10n.Number(tasks.Count - realized)), 12, FontWeights.Medium, Ui.TextSecondary);
                }
            }
            loadMore.Click += (_, _) => RealizeMore();
            laneScroll.ViewChanged += (_, _) =>
            {
                if (realized < tasks.Count && laneScroll.ScrollableHeight > 0 &&
                    laneScroll.VerticalOffset >= laneScroll.ScrollableHeight - 280)
                {
                    RealizeMore();
                }
            };
        }
        if (laneOffsets.TryGetValue(lane.Id, out var offset) && offset > 0) laneScroll.Loaded += (_, _) => laneScroll.ChangeView(null, offset, null, true);
        var column = new Border
        {
            Width = width,
            CornerRadius = new CornerRadius(8),
            Background = Ui.SubtleSecondary,
            BorderBrush = Ui.CardStroke,
            BorderThickness = new Thickness(1),
            Child = Ui.Rows("auto,*", LaneHeader(lane, tasks.Count), laneScroll),
            VerticalAlignment = VerticalAlignment.Stretch,
        }.Id($"lane-{lane.Name}", lane.Name);
        column.ContextFlyout = LaneMenu(lane);
        laneViews[lane.Id] = (lane, items, laneScroll, column, false);
        if (!adding) cachedLanes[lane.Id] = (signature, column, items, laneScroll);
        else cachedLanes.Remove(lane.Id);
        return column;
    }

    private FrameworkElement CollapsedLaneColumn(Lane lane)
    {
        var cutoff = Settings.Choice(SettingKey.DoneWindow, DoneWindow.Month).CutoffMillis();
        var count = Model.VisibleTasks(lane, cutoff).Count;
        var body = BuildCollapsedRailBody(lane, count);

        var column = new Border
        {
            Width = CollapsedLaneWidth,
            CornerRadius = new CornerRadius(8),
            Background = Ui.SubtleSecondary,
            BorderBrush = Ui.CardStroke,
            BorderThickness = new Thickness(1),
            Child = body,
            VerticalAlignment = VerticalAlignment.Stretch,
        }.Tip(L10n.Format("Board_ExpandDoneLaneTip", lane.Name, L10n.Number(count)))
         .Id($"lane-collapsed-{lane.Name}", L10n.Format("Board_CollapsedLaneName", lane.Name, L10n.Number(count)));
        column.ContextFlyout = LaneMenu(lane);
        column.PointerEntered += (_, _) =>
        {
            if (drag is null) column.BorderBrush = Ui.SurfaceStroke;
        };
        column.PointerExited += (_, _) =>
        {
            if (drag is null) column.BorderBrush = Ui.CardStroke;
        };
        column.Tapped += (_, e) =>
        {
            if (drag is not null) return;
            Settings.Set(SettingKey.DoneDisplay, DoneDisplay.Expanded);
            e.Handled = true;
        };
        laneViews[lane.Id] = (lane, new StackPanel(), new ScrollViewer(), column, true);
        return column;
    }

    private static StackPanel BuildCollapsedRailBody(Lane lane, int count)
    {
        var chevron = Ui.Icon("\uE76C", 11, Ui.TextTertiary);
        chevron.Width = 14;
        chevron.Height = 14;
        chevron.RenderTransformOrigin = new Point(0.5, 0.5);
        chevron.RenderTransform = new RotateTransform { Angle = 180 };

        var badge = new Border
        {
            MinWidth = 22,
            Height = 18,
            CornerRadius = new CornerRadius(9),
            Background = Ui.SubtleTertiary,
            Padding = new Thickness(5, 0, 5, 0),
            HorizontalAlignment = HorizontalAlignment.Center,
            Child = Ui.Text(count.ToString(CultureInfo.InvariantCulture), 11, FontWeights.SemiBold, Ui.TextSecondary).Center(),
        };

        var label = new TextBlock
        {
            Text = lane.Name,
            FontSize = 14,
            FontWeight = FontWeights.SemiBold,
            Foreground = Ui.TextSecondary,
            Width = 140,
            Height = 20,
            TextTrimming = TextTrimming.CharacterEllipsis,
            TextAlignment = TextAlignment.Left,
            RenderTransformOrigin = new Point(0, 0),
            RenderTransform = new RotateTransform { Angle = 90 },
        };
        Canvas.SetLeft(label, 31);
        Canvas.SetTop(label, 2);
        var labelHost = new Canvas
        {
            Width = 42,
            Height = 144,
            HorizontalAlignment = HorizontalAlignment.Center,
        };
        labelHost.Children.Add(label);

        var body = new StackPanel
        {
            Spacing = 8,
            Padding = new Thickness(0, 12, 0, 12),
            HorizontalAlignment = HorizontalAlignment.Center,
        };
        body.Children.Add(chevron.Center());
        body.Children.Add(Parts.StatusIcon(lane.Status).Center());
        body.Children.Add(badge);
        body.Children.Add(labelHost);
        return body;
    }

    private FrameworkElement BuildSwimlanesBoard(IReadOnlyList<Lane> columns, double width, SwimlaneGroup mode)
    {
        var cutoff = Settings.Choice(SettingKey.DoneWindow, DoneWindow.Month).CutoffMillis();
        var tasksByLane = columns.ToDictionary(l => l.Id, l => Model.VisibleTasks(l, cutoff));
        var allVisible = tasksByLane.Values.SelectMany(list => list).ToList();
        var density = Settings.Choice(SettingKey.Density, CardDensity.Comfortable);
        var spacing = density.Spacing();

        var headerRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = LaneSpacing };
        foreach (var lane in columns)
        {
            var collapsed = IsLaneCollapsed(lane);
            FrameworkElement headerCard;
            if (collapsed)
            {
                var count = tasksByLane[lane.Id].Count;
                var collapsedHeader = new Border
                {
                    Width = CollapsedLaneWidth,
                    CornerRadius = new CornerRadius(8),
                    Background = Ui.SubtleSecondary,
                    BorderBrush = Ui.CardStroke,
                    BorderThickness = new Thickness(1),
                    Padding = new Thickness(4, 8, 4, 8),
                    Child = Ui.Column(4,
                        Parts.StatusIcon(lane.Status).Center(),
                        Ui.Text(count.ToString(CultureInfo.InvariantCulture), 11, FontWeights.SemiBold, Ui.TextSecondary).Center()),
                }.Tip(L10n.Format("Board_ExpandLaneTip", lane.Name, L10n.Number(count)))
                 .Id($"lane-collapsed-{lane.Name}", L10n.Format("Board_CollapsedLaneName", lane.Name, L10n.Number(count)));
                collapsedHeader.ContextFlyout = LaneMenu(lane);
                collapsedHeader.PointerEntered += (_, _) =>
                {
                    if (drag is null) collapsedHeader.BorderBrush = Ui.SurfaceStroke;
                };
                collapsedHeader.PointerExited += (_, _) =>
                {
                    if (drag is null) collapsedHeader.BorderBrush = Ui.CardStroke;
                };
                collapsedHeader.Tapped += (_, e) =>
                {
                    if (drag is not null) return;
                    Settings.Set(SettingKey.DoneDisplay, DoneDisplay.Expanded);
                    e.Handled = true;
                };
                headerCard = collapsedHeader;
            }
            else
            {
                var header = LaneHeader(lane, tasksByLane[lane.Id].Count);
                var expandedHeader = new Border
                {
                    Width = width,
                    CornerRadius = new CornerRadius(8),
                    Background = Ui.SubtleSecondary,
                    BorderBrush = Ui.CardStroke,
                    BorderThickness = new Thickness(1),
                    Child = Model.AddingTaskInLaneId == lane.Id
                        ? Ui.Column(4, header, NewTaskField(lane).Margin(6, 0, 6, 6))
                        : header,
                }.Id($"lane-{lane.Name}", lane.Name);
                expandedHeader.ContextFlyout = LaneMenu(lane);
                headerCard = expandedHeader;
            }
            swimlaneHeaderColumns.Add((lane, headerCard));
            headerRow.Children.Add(headerCard);
        }
        headerRow.Children.Add(AddLaneColumn(width));

        var rows = SwimlaneRows(mode);
        var rowsHost = new StackPanel { Spacing = 10, Padding = new Thickness(0, 8, 0, 16) };
        foreach (var row in rows)
        {
            var rowTasks = allVisible.Where(task => MatchesSwimlane(task, row)).ToList();
            var isCollapsed = collapsedSwimlanes.Contains(row.Key);
            var section = new StackPanel { Spacing = 6 };
            section.Children.Add(SwimlaneRowHeader(row, rowTasks.Count, isCollapsed));
            if (!isCollapsed)
            {
                var cellsRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = LaneSpacing };
                foreach (var lane in columns)
                {
                    var laneCollapsed = IsLaneCollapsed(lane);
                    var cellTasks = tasksByLane[lane.Id].Where(task => MatchesSwimlane(task, row)).ToList();
                    var items = new StackPanel { Spacing = spacing, Padding = new Thickness(8) };
                    Border cell;
                    if (laneCollapsed)
                    {
                        cell = new Border
                        {
                            Width = CollapsedLaneWidth,
                            MinHeight = 64,
                            CornerRadius = new CornerRadius(8),
                            Background = Ui.SubtleSecondary,
                            BorderBrush = Ui.CardStroke,
                            BorderThickness = new Thickness(1),
                            Child = Ui.Text(cellTasks.Count > 0 ? cellTasks.Count.ToString(CultureInfo.InvariantCulture) : "·",
                                12, FontWeights.SemiBold, cellTasks.Count > 0 ? Ui.TextSecondary : Ui.TextTertiary).Center(),
                        }.Tip(L10n.Format("Board_ExpandDoneCellTip", lane.Name, L10n.Number(cellTasks.Count), row.Title));
                        cell.Tapped += (_, e) =>
                        {
                            if (drag is not null) return;
                            Settings.Set(SettingKey.DoneDisplay, DoneDisplay.Expanded);
                            e.Handled = true;
                        };
                    }
                    else
                    {
                        foreach (var task in cellTasks) items.Children.Add(Card(task, false, row));
                        if (cellTasks.Count == 0)
                        {
                            var outline = new Border
                            {
                                MinHeight = 44,
                                CornerRadius = new CornerRadius(6),
                                BorderBrush = Ui.Divider,
                                BorderThickness = new Thickness(1),
                                Opacity = 0.55,
                            };
                            var placeholder = new Grid { MinHeight = 44, Tag = "empty" };
                            placeholder.Children.Add(outline);
                            placeholder.Children.Add(Ui.Text("Empty", 12, null, Ui.TextSecondary).Center());
                            items.Children.Add(placeholder);
                        }
                        cell = new Border
                        {
                            Width = width,
                            MinHeight = 64,
                            CornerRadius = new CornerRadius(8),
                            Background = Ui.SubtleSecondary,
                            BorderBrush = Ui.CardStroke,
                            BorderThickness = new Thickness(1),
                            Child = items,
                        };
                    }
                    swimlaneCells.Add((lane, row, items, cell, laneCollapsed));
                    cellsRow.Children.Add(cell);
                }
                section.Children.Add(cellsRow);
            }
            rowsHost.Children.Add(section);
        }

        swimlaneVerticalScroll = new ScrollViewer
        {
            Content = rowsHost,
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollMode = ScrollMode.Disabled,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
        };
        if (swimlaneVerticalOffset > 0)
        {
            var savedOffset = swimlaneVerticalOffset;
            swimlaneVerticalScroll.Loaded += (_, _) => swimlaneVerticalScroll.ChangeView(null, savedOffset, null, true);
        }

        var boardGrid = Ui.Rows("auto,*", headerRow, swimlaneVerticalScroll);
        boardGrid.Padding = new Thickness(16, 16, 16, 0);
        return boardGrid;
    }

    private List<SwimlaneRow> SwimlaneRows(SwimlaneGroup mode)
    {
        var rows = new List<SwimlaneRow>();
        if (mode == SwimlaneGroup.Priority)
        {
            foreach (var p in new[] { Priority.Urgent, Priority.High, Priority.Medium, Priority.Low, Priority.None })
                rows.Add(new SwimlaneRow($"priority:{p}", p.Title(), mode, null, p, null));
            return rows;
        }
        if (mode == SwimlaneGroup.Label)
        {
            foreach (var label in Model.Labels)
                rows.Add(new SwimlaneRow($"label:{label.Id}", label.Name, mode, label.Id, null, label.Color));
            rows.Add(new SwimlaneRow("label:none", L10n.Get("Board_NoLabelGroup"), mode, null, null, null));
            return rows;
        }
        foreach (var module in Model.Modules)
            rows.Add(new SwimlaneRow($"module:{module.Id}", module.Name, mode, module.Id, null, null));
        rows.Add(new SwimlaneRow("module:none", L10n.Get("Board_NoModuleGroup"), mode, null, null, null));
        return rows;
    }

    private static bool MatchesSwimlane(TaskItem task, SwimlaneRow row) => row.Mode switch
    {
        SwimlaneGroup.Priority => task.Priority == row.PriorityValue,
        SwimlaneGroup.Label => row.ValueId is null ? task.LabelIds.Count == 0 : task.LabelIds.Contains(row.ValueId),
        _ => task.ModuleId == row.ValueId,
    };

    private FrameworkElement SwimlaneRowHeader(SwimlaneRow row, int count, bool collapsed)
    {
        var chevron = Ui.Icon(collapsed ? L10n.Chevron() : "\uE70D", 10, Ui.TextSecondary);
        var leading = new List<FrameworkElement> { chevron };
        if (row.PriorityValue is { } p) leading.Add(Parts.PriorityIcon(p, 12));
        else if (row.DotHex is { } hex) leading.Add(Ui.Dot(Ui.Hex(hex), 8));
        leading.Add(Ui.Text(row.Title, 12.5, FontWeights.SemiBold, Ui.TextPrimary));
        leading.Add(new Border
        {
            MinWidth = 20,
            Padding = new Thickness(6, 1, 6, 1),
            CornerRadius = new CornerRadius(10),
            Background = Ui.SubtleTertiary,
            Child = Ui.Text(L10n.BadgeNumber(count), 11, FontWeights.Medium, Ui.TextSecondary).Center(),
        });
        var button = new Button
        {
            Content = Ui.Row(8, leading.ToArray()),
            Background = Ui.Transparent,
            BorderBrush = Ui.Divider,
            BorderThickness = new Thickness(0, 0, 0, 1),
            CornerRadius = new CornerRadius(0),
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Left,
            Padding = new Thickness(4, 6, 8, 6),
        }.Id($"swimlane-row-{row.Key}", row.Title);
        button.Click += (_, _) =>
        {
            if (!collapsedSwimlanes.Add(row.Key)) collapsedSwimlanes.Remove(row.Key);
            Render();
        };
        return button;
    }

    private FrameworkElement LaneHeader(Lane lane, int count, bool preview = false)
    {
        var badge = new Border
        {
            MinWidth = 20,
            Height = 18,
            CornerRadius = new CornerRadius(9),
            Background = Ui.SubtleSecondary,
            Padding = new Thickness(6, 0, 6, 0),
            Child = Ui.Text(L10n.BadgeNumber(count), 11, FontWeights.SemiBold, Ui.TextSecondary).Center(),
        };
        var add = Ui.IconButton("", L10n.Format("Board_AddTaskToLane", lane.Name), () => ActivateLaneAdd(lane), 12)
            .Tip(NewTaskTooltip);
        add.AllowFocusOnInteraction = false;
        var more = Ui.IconButton("", L10n.Get("Board_LaneOptions"), () => { }, 12);
        if (!preview)
        {
            add.Id($"lane-add-{lane.Name}");
            more.Id($"lane-menu-{lane.Name}");
            more.Flyout = LaneMenu(lane);
        }
        if (lane.Status == TaskStatus.Done)
        {
            var collapseTip = L10n.Format("Board_CollapseLaneTip", lane.Name);
            var collapse = Ui.IconButton(L10n.Chevron(forward: true), collapseTip,
                () => Settings.Set(SettingKey.DoneDisplay, DoneDisplay.Collapsed), 11);
            var titleButton = new Button
            {
                Content = Ui.Row(8,
                    Parts.StatusIcon(lane.Status),
                    Ui.Text(lane.Name, 14, FontWeights.SemiBold),
                    badge),
                Background = Ui.Transparent,
                BorderThickness = new Thickness(0),
                Padding = new Thickness(4, 2, 6, 2),
                CornerRadius = new CornerRadius(4),
                HorizontalAlignment = HorizontalAlignment.Left,
                HorizontalContentAlignment = HorizontalAlignment.Left,
            }.Tip(collapseTip);
            if (!preview)
            {
                collapse.Id($"lane-collapse-{lane.Name}");
                titleButton.Click += (_, _) => Settings.Set(SettingKey.DoneDisplay, DoneDisplay.Collapsed);
            }
            var doneHeader = Ui.Columns("auto,*,auto,auto,auto", titleButton, null, collapse, add, more);
            doneHeader.Margin = new Thickness(8, 6, 6, 6);
            return doneHeader;
        }
        var header = Ui.Columns("auto,auto,auto,*,auto,auto",
            Parts.StatusIcon(lane.Status).Margin(0, 0, 8, 0),
            Ui.Text(lane.Name, 14, FontWeights.SemiBold).Margin(0, 0, 8, 0),
            badge, null, add, more);
        header.Margin = new Thickness(12, 8, 6, 6);
        if (Model.IsFirstBoard)
        {
            header.Margin = new Thickness(8, 8, 4, 6);
            header.SizeChanged += (_, e) => badge.Visibility = e.NewSize.Width < 196 ? Visibility.Collapsed : Visibility.Visible;
        }
        return header;
    }

    public void UpdateSelection(string? taskId)
    {
        if (selectedCardId == taskId) return;
        if (selectedCardId is { } prev && cardViews.TryGetValue(prev, out var prevCards))
        {
            foreach (var prevCard in prevCards)
            {
                prevCard.BorderBrush = Ui.CardStroke;
                prevCard.BorderThickness = new Thickness(1);
            }
        }
        selectedCardId = taskId;
        if (taskId is { } next && cardViews.TryGetValue(next, out var nextCards))
        {
            foreach (var nextCard in nextCards)
            {
                nextCard.BorderBrush = Ui.Accent;
                nextCard.BorderThickness = new Thickness(2);
            }
        }
        else if (taskId is not null)
        {
            shell.Invalidate();
        }
        cachedLanes.Clear();
    }

    private MenuFlyout LaneMenu(Lane lane) => Ui.LazyMenu(() => BuildLaneMenu(lane));

    private MenuFlyout BuildLaneMenu(Lane lane)
    {
        var menu = Ui.Menu();
        menu.Items.Add(Ui.Item(L10n.Get("Board_NewTaskWithDetails"), () => ActivateLaneAdd(lane, openDetails: true), "", "lane-new-task-details"));
        menu.Items.Add(Ui.Separator());
        if (lane.Status == TaskStatus.Done)
        {
            var collapsed = DoneMode == DoneDisplay.Collapsed;
            menu.Items.Add(Ui.Item(L10n.Get(collapsed ? "Cmd_ExpandDoneLanes" : "Cmd_CollapseDoneLanes"),
                () => Settings.Set(SettingKey.DoneDisplay, collapsed ? DoneDisplay.Expanded : DoneDisplay.Collapsed),
                L10n.Chevron(forward: !collapsed), "lane-toggle-done"));
            menu.Items.Add(Ui.Item(L10n.Get("Cmd_HideDoneLanes"),
                () => Settings.Set(SettingKey.DoneDisplay, DoneDisplay.Hidden),
                "\uED1A", "lane-hide-done"));
            menu.Items.Add(Ui.Separator());
        }
        menu.Items.Add(Ui.Item(L10n.Get("Common_RenameEllipsis"), () => Model.LaneBeingRenamed = lane, "", "lane-rename"));
        if (lane.Status == TaskStatus.Backlog) return menu;
        var countsAs = Ui.Submenu(L10n.Get("Board_CountsAs"), "", Names.BoardKinds.Select(status =>
            (MenuFlyoutItemBase)Ui.Radio(status.Title(), $"counts-{lane.Id}", lane.Status == status, () => Model.SetLaneStatus(status, lane))).ToArray());
        countsAs.Items.Add(Ui.Separator());
        countsAs.Items.Add(Ui.Header(L10n.Get("Board_CountsAsLine1")));
        countsAs.Items.Add(Ui.Header(L10n.Get("Board_CountsAsLine2")));
        menu.Items.Add(countsAs);
        menu.Items.Add(Ui.Separator());
        menu.Items.Add(Ui.Item(L10n.MoveLaneLabel(forward: false), () => Model.MoveLane(lane, -1), L10n.Arrow(forward: false), "lane-move-left", Model.CanMoveLane(lane, -1)));
        menu.Items.Add(Ui.Item(L10n.MoveLaneLabel(forward: true), () => Model.MoveLane(lane, 1), L10n.Arrow(forward: true), "lane-move-right", Model.CanMoveLane(lane, 1)));
        menu.Items.Add(Ui.Separator());
        menu.Items.Add(Ui.Item(L10n.Get("Board_DeleteLane"), () => Model.LanePendingDeletion = lane, "", "lane-delete"));
        return menu;
    }

    private FrameworkElement AddLaneColumn(double width)
    {
        if (addingLane)
        {
            var box = new TextBox { PlaceholderText = L10n.Get("Board_LaneNamePlaceholder"), Width = width }.Id("add-lane-name");
            var isComposing = Ui.TrackComposition(box);
            var done = false;
            void Finish(bool save)
            {
                if (done) return;
                done = true;
                addingLane = false;
                if (save && box.Text.Trim().Length > 0) Model.CreateLane(box.Text.Trim());
                shell.Invalidate();
            }
            box.KeyDown += (_, e) =>
            {
                if (isComposing()) return;
                if (e.Key == VirtualKey.Enter) { Finish(true); e.Handled = true; }
                if (e.Key == VirtualKey.Escape) { Finish(false); e.Handled = true; }
            };
            box.LostFocus += (_, _) =>
            {
                if (!rendering) Finish(true);
            };
            box.Loaded += (_, _) => box.Focus(FocusState.Programmatic);
            return box.Align(vertical: VerticalAlignment.Top);
        }
        var button = new Button
        {
            Content = Ui.Icon("", 14),
            Width = AddLaneWidth,
            Height = AddLaneWidth,
            VerticalAlignment = VerticalAlignment.Top,
            Padding = new Thickness(0),
        }.Tip(L10n.Get("Board_AddLane")).Id("add-lane");
        button.Click += (_, _) =>
        {
            addingLane = true;
            shell.Invalidate();
        };
        return button;
    }

    private void FlushInlineDraft()
    {
        if (inlineDraft is not { } draft) return;
        inlineDraft = null;
        draft.MarkFinished();
        var title = draft.Box.Text.Trim();
        if (title.Length > 0) Model.AddTask(title, draft.Lane);
    }

    private void ActivateLaneAdd(Lane lane, bool? openDetails = null)
    {
        var wantsDetails = openDetails ?? MainWindow.ShiftIsDown();
        if (!wantsDetails && inlineDraft is { } current && current.Lane.Id == lane.Id)
        {
            current.Box.Focus(FocusState.Programmatic);
            return;
        }
        FlushInlineDraft();
        Model.BeginTaskFromLane(lane, wantsDetails);
    }

    private FrameworkElement NewTaskField(Lane lane)
    {
        var box = new TextBox
        {
            PlaceholderText = L10n.Get("Board_TaskTitlePlaceholder"),
            AcceptsReturn = false,
            TextWrapping = TextWrapping.Wrap,
        }.Id($"new-task-field-{lane.Name}");
        var isComposing = Ui.TrackComposition(box);
        var finished = false;
        inlineDraft = (lane, box, () => finished = true);
        box.KeyDown += (_, e) =>
        {
            if (isComposing()) return;
            if (e.Key == VirtualKey.Enter)
            {
                e.Handled = true;
                var title = box.Text.Trim();
                if (title.Length == 0)
                {
                    finished = true;
                    inlineDraft = null;
                    Model.AddingTaskInLaneId = null;
                    return;
                }
                finished = true;
                inlineDraft = null;
                Model.AddTask(title, lane);
            }
            if (e.Key == VirtualKey.Escape)
            {
                e.Handled = true;
                finished = true;
                inlineDraft = null;
                Model.AddingTaskInLaneId = null;
            }
        };
        box.LostFocus += (_, _) =>
        {
            if (finished || rendering || box.XamlRoot is null) return;
            finished = true;
            inlineDraft = null;
            var title = box.Text.Trim();
            if (title.Length > 0) Model.AddTask(title, lane);
            Model.AddingTaskInLaneId = null;
        };
        box.Loaded += (_, _) => box.Focus(FocusState.Programmatic);
        box.Unloaded += (_, _) =>
        {
            if (inlineDraft?.Box == box) inlineDraft = null;
        };
        return box;
    }


    public FrameworkElement Card(TaskItem task, bool isGhost = false) => Card(task, isGhost, null, preview: false);

    private FrameworkElement Card(TaskItem task, bool isGhost, SwimlaneRow? swimlane, bool preview = false)
    {
        var density = Settings.Choice(SettingKey.Density, CardDensity.Comfortable);
        var selected = !isGhost && !preview && Model.SelectedTaskId == task.Id;
        var labels = Model.LabelsOf(task);
        var module = Model.ModuleOf(task);
        var showsPriority = Settings.Bool(SettingKey.ShowPriority) && task.Priority != Priority.None;
        var showsDue = Settings.Bool(SettingKey.ShowDueDate) && task.DueDate is not null;
        var showsLabels = Settings.Bool(SettingKey.ShowLabels) && labels.Count > 0;
        var showsModule = Settings.Bool(SettingKey.ShowModule) && module is not null;
        var isBlocked = Model.IsBlocked(task.Id);
        var subtasks = Model.SubtaskProgress(task);
        var showsSubtasks = subtasks.Total > 0;
        var isDone = task.Status == TaskStatus.Done;

        var column = new StackPanel { Spacing = density.Spacing() };
        var showsId = Settings.Bool(SettingKey.ShowTaskId);
        if (showsId || showsPriority)
        {
            var left = showsId
                ? (UIElement)Ui.Row(5, Parts.KindIcon(task.Kind, 12), Ui.Text(L10n.Ltr(Model.Identifier(task)), 11, FontWeights.Medium, Ui.TextTertiary))
                : new Grid();
            var right = showsPriority ? Parts.PriorityIcon(task.Priority, 12, isDone) : null;
            column.Children.Add(Ui.Columns("*,auto", left, right));
        }
        if (!isGhost && !preview && Model.RenamingTaskId == task.Id)
        {
            column.Children.Add(TitleField(task));
        }
        else
        {
            var title = new TextBlock
            {
                Text = task.Title,
                FontSize = 13.5,
                FontWeight = FontWeights.Medium,
                Foreground = isDone ? Ui.TextSecondary : Ui.TextPrimary,
                TextWrapping = TextWrapping.Wrap,
                TextReadingOrder = TextReadingOrder.DetectFromContent,
                MaxLines = 4,
                TextTrimming = TextTrimming.CharacterEllipsis,
            }.Tip(task.Title);
            if (!isGhost && !preview)
            {
                title.Tapped += (_, e) =>
                {
                    if (drag is not null) return;
                    Model.ClickTitle(task);
                    e.Handled = true;
                };
            }
            column.Children.Add(title);
        }
        if (isBlocked || showsSubtasks || showsDue || showsLabels || showsModule || task.AgentSession.Holds())
        {
            var chips = new FlowPanel { Spacing = 4 };
            if (isBlocked) chips.Children.Add(Parts.BlockedChip());
            if (showsSubtasks)
            {
                chips.Children.Add(Parts.Chip(Ui.Icon("\uE8FD", 11, Ui.TextSecondary), $"{subtasks.Done}/{subtasks.Total}", tip: $"{subtasks.Done} of {subtasks.Total} subtasks done"));
            }
            if (showsLabels)
            {
                if (labels.Count > 2)
                {
                    chips.Children.Add(Parts.Chip(Ui.Dot(Ui.Token(labels[0].Color), 7), L10n.Plural("Count_Label", labels.Count), tip: string.Join(", ", labels.Select(label => label.Name))));
                }
                else
                {
                    foreach (var label in labels) chips.Children.Add(Parts.LabelChip(label));
                }
            }
            if (showsModule && module is not null) chips.Children.Add(Parts.Chip(Ui.Icon("", 10.5, Ui.TextSecondary), module.Name, tip: L10n.Format("Board_ModuleTip", module.Name), maxTextWidth: 140));
            if (showsDue && task.DueDate is { } due) chips.Children.Add(Parts.DueChip(due, isDone));
            if (task.AgentSession.Holds()) chips.Children.Add(Parts.AgentChip(task));
            column.Children.Add(chips);
        }

        var style = Settings.Choice(SettingKey.CardStyle, CardStyle.Glass);
        var card = new WorkItemCard
        {
            Children = { column },
            Padding = new Thickness(density.Padding()),
            CornerRadius = new CornerRadius(6),
            Background = style == CardStyle.Solid ? Ui.SolidLayer : Ui.CardBackground,
            BorderBrush = selected ? Ui.Accent : Ui.CardStroke,
            BorderThickness = new Thickness(selected ? 2 : 1),
            Tag = task.Id,
        };
        if (isGhost)
        {
            var baseColor = ((SolidColorBrush)Ui.SolidLayer).Color;
            var theme = shell.Backdrop.CurrentTheme();
            card.Background = Ui.HexBrush(Hsb.Mix(Ui.ToHex(baseColor), theme.Base, theme.Intensity * 0.25));
            card.BorderBrush = Ui.SurfaceStroke;
            card.Shadow = new ThemeShadow();
            card.Translation = new System.Numerics.Vector3(0, 0, 24);
            return card;
        }
        if (preview) return card;
        card.Id($"card-{Model.Identifier(task)}", task.Title);
        card.Activate = () =>
        {
            if (drag is not null) return;
            Model.SelectedTaskId = task.Id;
            root.Focus(FocusState.Programmatic);
        };
        card.PointerEntered += (_, _) =>
        {
            if (Model.SelectedTaskId != task.Id && drag is null) card.BorderBrush = Ui.SurfaceStroke;
        };
        card.PointerExited += (_, _) =>
        {
            if (Model.SelectedTaskId != task.Id) card.BorderBrush = Ui.CardStroke;
        };
        card.Tapped += (_, _) => card.Activate?.Invoke();
        card.DoubleTapped += (_, _) => Model.OpenInSheet(task);
        card.ContextFlyout = Parts.TaskMenu(shell, task);
        card.PointerPressed += (_, e) => Press(card, task, swimlane, e);
        if (!cardViews.TryGetValue(task.Id, out var list))
        {
            list = new List<WorkItemCard>(1);
            cardViews[task.Id] = list;
        }
        list.Add(card);
        return card;
    }

    private sealed class WorkItemCard : Grid
    {
        public Action? Activate { get; set; }

        protected override AutomationPeer OnCreateAutomationPeer() =>
            Activate is null ? base.OnCreateAutomationPeer() : new CardPeer(this);

        private sealed class CardPeer(WorkItemCard card) : FrameworkElementAutomationPeer(card), IInvokeProvider
        {
            protected override AutomationControlType GetAutomationControlTypeCore() => AutomationControlType.Button;

            protected override object GetPatternCore(PatternInterface patternInterface) =>
                patternInterface == PatternInterface.Invoke ? this : base.GetPatternCore(patternInterface);

            public void Invoke() => card.DispatcherQueue.TryEnqueue(() => card.Activate?.Invoke());
        }
    }

    private FrameworkElement TitleField(TaskItem task)
    {
        var box = new TextBox { Text = task.Title, TextWrapping = TextWrapping.Wrap, FontWeight = FontWeights.Medium }.Id("card-rename");
        var isComposing = Ui.TrackComposition(box);
        var done = false;
        box.KeyDown += (_, e) =>
        {
            if (isComposing()) return;
            if (e.Key == VirtualKey.Enter)
            {
                done = true;
                e.Handled = true;
                Model.RenameTask(task, box.Text);
            }
            if (e.Key == VirtualKey.Escape)
            {
                done = true;
                e.Handled = true;
                Model.RenamingTaskId = null;
            }
        };
        box.LostFocus += (_, _) =>
        {
            if (done || rendering) return;
            done = true;
            Model.RenameTask(task, box.Text);
        };
        box.Loaded += (_, _) =>
        {
            box.Focus(FocusState.Programmatic);
            box.SelectAll();
        };
        return box;
    }


    private sealed class Drag
    {
        public required TaskItem Task;
        public required WorkItemCard Card;
        public required Point Start;
        public required Point Grab;
        public required Pointer Pointer;
        public required UIElement CaptureOwner;
        public FrameworkElement? Ghost;
        public Border? Placeholder;
        public Border? HighlightedTarget;
        public string? TargetLane;
        public SwimlaneRow? SourceSwimlane;
        public SwimlaneRow? TargetSwimlane;
        public int Slot;
        public bool DroppedOnCollapsed;
        public bool Lifted;
        public bool Landing => Session.Landing;
        public required BoardDragSession Session;
        public readonly List<FrameworkElement> HiddenElements = new();
    }

    private void Press(WorkItemCard card, TaskItem task, SwimlaneRow? swimlane, PointerRoutedEventArgs e)
    {
        if (doneMotion.IsRunning)
        {
            doneMotion.Stop();
            scroll.HorizontalScrollBarVisibility = ScrollBarVisibility.Auto;
            FitLanes();
        }
        var point = e.GetCurrentPoint(card);
        if (!point.Properties.IsLeftButtonPressed || drag is not null || Model.RenamingTaskId == task.Id) return;
        drag = new Drag
        {
            Task = task,
            Card = card,
            Start = e.GetCurrentPoint(shell.Overlay).Position,
            Grab = point.Position,
            Pointer = e.Pointer,
            CaptureOwner = card,
            SourceSwimlane = swimlane,
            Session = new BoardDragSession
            {
                Task = task,
                SourceSwimlane = ToSwimlaneTarget(swimlane),
            },
        };
        if (!card.CapturePointer(e.Pointer)) drag = null;
    }

    private void MoveDrag(PointerRoutedEventArgs e)
    {
        if (drag is not { Landing: false } current || current.Pointer.PointerId != e.Pointer.PointerId) return;
        var position = e.GetCurrentPoint(shell.Overlay).Position;
        if (!current.Lifted)
        {
            if (Math.Abs(position.X - current.Start.X) < 4 && Math.Abs(position.Y - current.Start.Y) < 4) return;
            current.CaptureOwner = root;
            current.Card.ReleasePointerCapture(e.Pointer);
            if (!root.CapturePointer(e.Pointer))
            {
                drag = null;
                return;
            }
            Lift();
        }
        if (current.Ghost is { } ghost)
        {
            Canvas.SetLeft(ghost, position.X - current.Grab.X);
            Canvas.SetTop(ghost, position.Y - current.Grab.Y);
        }
        AutoScroll(position);
        UpdateTarget(position);
    }

    private void Lift()
    {
        if (drag is null) return;
        drag.Lifted = true;
        Model.IsDragging = true;
        if (Motion.Enabled)
        {
            foreach (var lane in laneViews.Values)
                lane.Items.ChildrenTransitions = new TransitionCollection { new RepositionThemeTransition { IsStaggeringEnabled = false } };
            foreach (var cell in swimlaneCells)
                cell.Items.ChildrenTransitions = new TransitionCollection { new RepositionThemeTransition { IsStaggeringEnabled = false } };
        }
        var ghost = Card(drag.Task, isGhost: true);
        ghost.Width = drag.Card.ActualWidth;
        ghost.IsHitTestVisible = false;
        ghost.Id("drag-ghost");
        shell.Overlay.Children.Add(ghost);
        drag.Ghost = ghost;
        drag.Card.Opacity = 0;
        drag.Placeholder = new Border
        {
            Height = Math.Max(drag.Card.ActualHeight, 44),
            CornerRadius = new CornerRadius(6),
            BorderBrush = Ui.Accent,
            BorderThickness = new Thickness(1.5),
            Background = Ui.Solid(Ui.AccentColor with { A = 0x16 }),
            Tag = "placeholder",
        }.Id("drop-placeholder");
    }

    private void UpdateTarget(Point position)
    {
        if (drag?.Placeholder is not { } placeholder) return;
        var viewport = scroll.TransformToVisual(shell.Overlay).TransformBounds(new Rect(0, 0, scroll.ActualWidth, scroll.ActualHeight));
        if (!viewport.Contains(position))
        {
            ResetDropSlot(drag);
            return;
        }
        if (swimlaneCells.Count > 0)
        {
            UpdateSwimlaneTarget(position, placeholder);
            return;
        }
        string? laneId = null;
        var bestDistance = double.MaxValue;
        foreach (var (id, view) in laneViews)
        {
            var bounds = view.Column.TransformToVisual(shell.Overlay).TransformBounds(new Rect(0, 0, view.Column.ActualWidth, view.Column.ActualHeight));
            if (position.X >= bounds.Left - LaneSpacing / 2 && position.X <= bounds.Right + LaneSpacing / 2)
            {
                laneId = id;
                break;
            }
            var centerX = bounds.Left + bounds.Width / 2;
            var distance = Math.Abs(position.X - centerX);
            if (distance < bestDistance)
            {
                bestDistance = distance;
                laneId = id;
            }
        }
        if (laneId is null)
        {
            ResetDropSlot(drag);
            return;
        }
        var targetView = laneViews[laneId];
        if (targetView.Collapsed)
        {
            if (drag.TargetLane == laneId && ReferenceEquals(drag.HighlightedTarget, targetView.Column)) return;
            drag.TargetLane = laneId;
            drag.Slot = 0;
            (placeholder.Parent as Panel)?.Children.Remove(placeholder);
            HighlightDropTarget(drag, targetView.Column);
            drag.Card.Visibility = Visibility.Collapsed;
            return;
        }
        HighlightDropTarget(drag, null);
        var items = targetView.Items;
        var slot = 0;
        foreach (var child in items.Children.OfType<WorkItemCard>())
        {
            if (child.Tag is not string id || id == drag.Task.Id) continue;
            var bounds = child.TransformToVisual(shell.Overlay).TransformBounds(new Rect(0, 0, child.ActualWidth, child.ActualHeight));
            if (position.Y > bounds.Top + bounds.Height / 2) slot++;
        }
        if (laneId == drag.TargetLane && slot == drag.Slot && placeholder.Parent is not null) return;
        drag.TargetLane = laneId;
        drag.Slot = slot;
        (placeholder.Parent as Panel)?.Children.Remove(placeholder);
        var index = items.Children.Count;
        var seen = 0;
        for (var i = 0; i < items.Children.Count; i++)
        {
            var child = items.Children[i];
            if (child is TextBox) continue;
            if (child is WorkItemCard { Tag: string id })
            {
                if (id == drag.Task.Id) continue;
                if (seen == slot)
                {
                    index = i;
                    break;
                }
                seen++;
                continue;
            }
            index = i;
            break;
        }
        items.Children.Insert(Math.Min(index, items.Children.Count), placeholder);
        drag.Card.Visibility = Visibility.Collapsed;
    }

    private void UpdateSwimlaneTarget(Point position, Border placeholder)
    {
        if (drag is null) return;
        (Lane Lane, SwimlaneRow Row, StackPanel Items, Border Cell, bool Collapsed)? best = null;
        var bestDistance = double.MaxValue;
        foreach (var cell in swimlaneCells)
        {
            var bounds = cell.Cell.TransformToVisual(shell.Overlay).TransformBounds(new Rect(0, 0, cell.Cell.ActualWidth, cell.Cell.ActualHeight));
            if (bounds.Contains(position))
            {
                best = cell;
                break;
            }
            var dx = position.X < bounds.Left ? bounds.Left - position.X : position.X > bounds.Right ? position.X - bounds.Right : 0;
            var dy = position.Y < bounds.Top ? bounds.Top - position.Y : position.Y > bounds.Bottom ? position.Y - bounds.Bottom : 0;
            var dist = dx * dx + dy * dy;
            if (dist < bestDistance)
            {
                bestDistance = dist;
                best = cell;
            }
        }
        if (best is not { } target)
        {
            ResetDropSlot(drag);
            return;
        }
        if (target.Collapsed)
        {
            if (target.Lane.Id == drag.TargetLane && target.Row.Key == drag.TargetSwimlane?.Key && ReferenceEquals(drag.HighlightedTarget, target.Cell)) return;
            RestoreHiddenElements(drag);
            drag.TargetLane = target.Lane.Id;
            drag.TargetSwimlane = target.Row;
            drag.Slot = 0;
            drag.DroppedOnCollapsed = true;
            (placeholder.Parent as Panel)?.Children.Remove(placeholder);
            HighlightDropTarget(drag, target.Cell);
            drag.Card.Visibility = Visibility.Collapsed;
            return;
        }
        HighlightDropTarget(drag, null);
        var items = target.Items;
        var slot = 0;
        foreach (var child in items.Children.OfType<WorkItemCard>())
        {
            if (child.Tag is not string id || id == drag.Task.Id) continue;
            var bounds = child.TransformToVisual(shell.Overlay).TransformBounds(new Rect(0, 0, child.ActualWidth, child.ActualHeight));
            if (position.Y > bounds.Top + bounds.Height / 2) slot++;
        }
        if (target.Lane.Id == drag.TargetLane && target.Row.Key == drag.TargetSwimlane?.Key && slot == drag.Slot && placeholder.Parent is not null) return;
        RestoreHiddenElements(drag);
        drag.TargetLane = target.Lane.Id;
        drag.TargetSwimlane = target.Row;
        drag.Slot = slot;
        drag.DroppedOnCollapsed = false;
        (placeholder.Parent as Panel)?.Children.Remove(placeholder);
        foreach (var child in items.Children)
        {
            if (child is FrameworkElement element && Equals(element.Tag, "empty"))
                HideForPreview(drag, element);
            else if (child is WorkItemCard duplicate && !ReferenceEquals(duplicate, drag.Card) && duplicate.Tag is string dupId && dupId == drag.Task.Id)
                HideForPreview(drag, duplicate);
        }
        var index = items.Children.Count;
        var seen = 0;
        for (var i = 0; i < items.Children.Count; i++)
        {
            var child = items.Children[i];
            if (child is WorkItemCard { Tag: string id })
            {
                if (id == drag.Task.Id) continue;
                if (seen == slot)
                {
                    index = i;
                    break;
                }
                seen++;
                continue;
            }
            index = i;
            break;
        }
        items.Children.Insert(Math.Min(index, items.Children.Count), placeholder);
        drag.Card.Visibility = Visibility.Collapsed;
    }

    private static void HighlightDropTarget(Drag current, Border? target)
    {
        if (ReferenceEquals(current.HighlightedTarget, target)) return;
        if (current.HighlightedTarget is { } previous)
        {
            previous.BorderBrush = Ui.CardStroke;
            previous.BorderThickness = new Thickness(1);
            previous.Background = Ui.SubtleSecondary;
        }
        current.HighlightedTarget = target;
        if (target is not null)
        {
            target.BorderBrush = Ui.Accent;
            target.BorderThickness = new Thickness(1.5);
            target.Background = Ui.Solid(Ui.AccentColor with { A = 0x1A });
        }
    }

    private static void HideForPreview(Drag current, FrameworkElement element)
    {
        if (element.Visibility == Visibility.Collapsed) return;
        element.Visibility = Visibility.Collapsed;
        current.HiddenElements.Add(element);
    }

    private static void RestoreHiddenElements(Drag current)
    {
        foreach (var element in current.HiddenElements) element.Visibility = Visibility.Visible;
        current.HiddenElements.Clear();
    }

    private static void ResetDropSlot(Drag current)
    {
        current.TargetLane = null;
        current.TargetSwimlane = null;
        current.DroppedOnCollapsed = false;
        HighlightDropTarget(current, null);
        RestoreHiddenElements(current);
        if (current.Placeholder?.Parent is Panel panel) panel.Children.Remove(current.Placeholder);
        current.Card.Visibility = Visibility.Visible;
    }

    private void CancelDrag()
    {
        if (drag is not { } current) return;
        drag = null;
        landing.Stop();
        current.CaptureOwner.ReleasePointerCapture(current.Pointer);
        ResetDropSlot(current);
        current.Card.Opacity = 1;
        if (current.Ghost is { } ghost) shell.Overlay.Children.Remove(ghost);
        Model.IsDragging = false;
    }

    private void AutoScroll(Point position)
    {
        var bounds = scroll.TransformToVisual(shell.Overlay).TransformBounds(new Rect(0, 0, scroll.ActualWidth, scroll.ActualHeight));
        if (!bounds.Contains(position)) return;
        if (position.X < bounds.Left + EdgeZone)
        {
            var ratio = Math.Clamp((bounds.Left + EdgeZone - position.X) / EdgeZone, 0.25, 1.5);
            scroll.ChangeView(Math.Max(0, scroll.HorizontalOffset - EdgeStep * ratio), null, null, true);
        }
        else if (position.X > bounds.Right - EdgeZone)
        {
            var ratio = Math.Clamp((position.X - (bounds.Right - EdgeZone)) / EdgeZone, 0.25, 1.5);
            scroll.ChangeView(scroll.HorizontalOffset + EdgeStep * ratio, null, null, true);
        }
        if (drag?.TargetLane is { } laneId && laneViews.TryGetValue(laneId, out var laneView) && !laneView.Collapsed)
        {
            var laneBounds = laneView.Scroll.TransformToVisual(shell.Overlay).TransformBounds(new Rect(0, 0, laneView.Scroll.ActualWidth, laneView.Scroll.ActualHeight));
            if (position.Y < laneBounds.Top + EdgeZone)
            {
                laneView.Scroll.ChangeView(null, Math.Max(0, laneView.Scroll.VerticalOffset - EdgeStep), null, true);
            }
            else if (position.Y > laneBounds.Bottom - EdgeZone)
            {
                laneView.Scroll.ChangeView(null, laneView.Scroll.VerticalOffset + EdgeStep, null, true);
            }
        }
    }

    private void Release(PointerRoutedEventArgs e)
    {
        if (drag is not { } current || current.Pointer.PointerId != e.Pointer.PointerId) return;
        if (current.Lifted)
        {
            UpdateTarget(e.GetCurrentPoint(shell.Overlay).Position);
            Land();
        }
        else drag = null;
        current.CaptureOwner.ReleasePointerCapture(e.Pointer);
    }

    private void CaptureLost(PointerRoutedEventArgs e)
    {
        if (drag is not { Landing: false } current || !ReferenceEquals(e.OriginalSource, current.CaptureOwner) ||
            current.Pointer.PointerId != e.Pointer.PointerId) return;
        if (!current.Lifted)
        {
            drag = null;
            return;
        }
        ResetDropSlot(current);
        Land();
    }

    private void Land()
    {
        if (drag is not { Landing: false, Ghost: { } ghost } current) return;
        root.UpdateLayout();
        var target = current.Placeholder is { Parent: not null } slot
            ? slot.TransformToVisual(shell.Overlay).TransformPoint(new Point(0, 0))
            : current.HighlightedTarget is { } collapsedTarget
                ? collapsedTarget.TransformToVisual(shell.Overlay).TransformPoint(new Point(4, 12))
                : current.Card.TransformToVisual(shell.Overlay).TransformPoint(new Point(0, 0));
        var from = new Point(Canvas.GetLeft(ghost), Canvas.GetTop(ghost));

        // Commit synchronously while the source project's lanes and tasks are still loaded;
        // Landing becomes true first so model invalidations cannot restart or rebuild mid-glide.
        current.Session.TargetLaneId = current.TargetLane;
        current.Session.TargetSwimlane = ToSwimlaneTarget(current.TargetSwimlane);
        current.Session.Slot = current.Slot;
        current.Session.DroppedOnCollapsed = current.DroppedOnCollapsed;
        current.Session.Lifted = current.Lifted;
        if (current.TargetSwimlane is { } targetRow && current.TargetLane is { } targetLaneId
            && Model.Lanes.FirstOrDefault(lane => lane.Id == targetLaneId) is { } targetLane)
        {
            var cutoff = Settings.Choice(SettingKey.DoneWindow, DoneWindow.Month).CutoffMillis();
            current.Session.TargetCellIds = Model.VisibleTasks(targetLane, cutoff)
                .Where(item => MatchesSwimlane(item, targetRow))
                .Select(item => item.Id)
                .ToList();
        }
        else
        {
            current.Session.TargetCellIds = Array.Empty<string>();
        }
        current.Session.Land(Model, Settings, current.TargetLane is { } laneId && laneViews.ContainsKey(laneId));

        landing.Start(185, progress =>
        {
            Canvas.SetLeft(ghost, from.X + (target.X - from.X) * progress);
            Canvas.SetTop(ghost, from.Y + (target.Y - from.Y) * progress);
        }, () => Finish(current));
    }

    private void Finish(Drag finished)
    {
        if (!ReferenceEquals(drag, finished)) return;
        drag = null;
        HighlightDropTarget(finished, null);
        RestoreHiddenElements(finished);
        Model.IsDragging = false;
        finished.Session.Finish();
        shell.RenderNow();
        if (finished.Ghost is { } ghost) shell.Overlay.Children.Remove(ghost);
    }

    /// Another project opens, or the board unloads. A held card goes back unwritten;
    /// a released card already committed in Land() so cleanup only stops the visual glide.
    private void LeaveProject()
    {
        if (drag is not { } current) return;
        CancelDrag();
        current.Session.LeaveProject();
    }

    private static BoardSwimlaneTarget? ToSwimlaneTarget(SwimlaneRow? row) =>
        row is null ? null : new BoardSwimlaneTarget(row.Mode, row.ValueId, row.PriorityValue);
}

public sealed class FlowPanel : Panel
{
    public double Spacing { get; set; } = 4;

    protected override Size MeasureOverride(Size availableSize)
    {
        double x = 0, y = 0, line = 0, widest = 0;
        foreach (var child in Children)
        {
            child.Measure(new Size(availableSize.Width, double.PositiveInfinity));
            var size = child.DesiredSize;
            if (x > 0 && x + size.Width > availableSize.Width)
            {
                y += line + Spacing;
                x = 0;
                line = 0;
            }
            x += size.Width + Spacing;
            line = Math.Max(line, size.Height);
            widest = Math.Max(widest, x - Spacing);
        }
        return new Size(double.IsInfinity(availableSize.Width) ? widest : Math.Min(widest, availableSize.Width), y + line);
    }

    protected override Size ArrangeOverride(Size finalSize)
    {
        double x = 0, y = 0, line = 0;
        foreach (var child in Children)
        {
            var size = child.DesiredSize;
            if (x > 0 && x + size.Width > finalSize.Width)
            {
                y += line + Spacing;
                x = 0;
                line = 0;
            }
            child.Arrange(new Rect(x, y, Math.Min(size.Width, finalSize.Width), size.Height));
            x += size.Width + Spacing;
            line = Math.Max(line, size.Height);
        }
        return finalSize;
    }
}
