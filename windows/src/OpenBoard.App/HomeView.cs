using System.Globalization;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using OpenBoard.Core;

namespace OpenBoard.App;

public sealed class HomeView
{
    private readonly MainWindow shell;
    private readonly TextBlock previewName = new() { FontSize = 18, FontWeight = FontWeights.SemiBold, TextTrimming = TextTrimming.CharacterEllipsis };
    private readonly TextBlock previewHint = new() { TextWrapping = TextWrapping.Wrap, TextAlignment = TextAlignment.Center };
    private readonly TextBlock previewKey = new() { FontSize = 12 };
    private readonly Border previewIcon = new();
    private FrameworkElement? draftPreview;
    private bool draftPreviewIsDark;
    private readonly ScrollViewer scroll = new() { HorizontalScrollMode = ScrollMode.Disabled };
    private readonly ContentControl host = new() { HorizontalContentAlignment = HorizontalAlignment.Stretch, VerticalContentAlignment = VerticalAlignment.Stretch };

    public FrameworkElement Element => host;
    private AppModel Model => shell.Model;

    public HomeView(MainWindow shell)
    {
        this.shell = shell;
        host.Id("home");
    }

    public void UpdateDraftPreview()
    {
        if (Model.Projects.Count != 0 || Model.ProjectDraft is not { } draft) return;
        var name = draft.Name.Trim();
        previewName.Text = name.Length == 0 ? "Your project" : name;
        previewIcon.Child = Parts.ProjectIcon(draft, 20);
        previewKey.Text = Model.DraftKeyError is not null || (name.Length == 0 && !Model.DraftKeyEdited)
            ? "KEY-1" : $"{Model.DraftKey}-1";
        previewHint.Text = name.Length == 0 ? "Enter a name in the sidebar to get started."
            : Model.DraftKeyError is not null ? "Fix the key or clear it to use the suggested one."
            : "Press Enter or choose Create to open your board.";
    }

    private FrameworkElement DraftPreview()
    {
        previewName.Foreground = Ui.TextPrimary;
        previewHint.Foreground = previewKey.Foreground = Ui.TextSecondary;
        previewName.Id("preview-project-name");
        previewKey.Id("preview-task-id");
        UpdateDraftPreview();

        Border Lane(TaskStatus status)
        {
            var header = Ui.Row(6, Parts.StatusIcon(status), Ui.Text(status.Title(), 13, FontWeights.SemiBold));
            var lane = Ui.Column(12, header);
            if (status == TaskStatus.Todo)
                lane.Children.Add(Ui.Card(Ui.Column(4, previewKey, Ui.Text("Your first task", 13, wrap: true)), 9, 6));
            var card = Ui.Card(lane, 10);
            card.MinHeight = 118;
            return card;
        }

        var lanes = Ui.Columns("*,8,*,8,*,8,*", Lane(TaskStatus.Backlog), null, Lane(TaskStatus.Todo), null,
            Lane(TaskStatus.Doing), null, Lane(TaskStatus.Done));
        var header = Ui.Columns("auto,10,*,12,auto", previewIcon, null, previewName, null, Ui.Caption("Board preview"));
        var board = Ui.Card(Ui.Column(18, header, lanes), 18, 12);
        var title = Ui.Title("Create your first project").Center();
        title.TextWrapping = TextWrapping.Wrap;
        title.TextAlignment = TextAlignment.Center;
        var body = Ui.Column(28, Ui.Column(8, title, previewHint), board);
        body.MaxWidth = 680;
        body.Padding = new Thickness(20);
        body.VerticalAlignment = VerticalAlignment.Center;
        body.SizeChanged += (_, e) =>
        {
            var compact = e.NewSize.Width < 604;
            title.FontSize = compact ? 22 : 28;
            if (compact == (lanes.RowDefinitions.Count > 0)) return;
            lanes.RowDefinitions.Clear();
            if (compact)
            {
                lanes.RowDefinitions.Add(new RowDefinition());
                lanes.RowDefinitions.Add(new RowDefinition());
            }
            lanes.RowSpacing = 8;
            for (var i = 0; i < lanes.Children.Count; i++)
            {
                var lane = (FrameworkElement)lanes.Children[i];
                Grid.SetColumn(lane, compact ? i % 2 * 4 : i * 2);
                Grid.SetColumnSpan(lane, compact ? 3 : 1);
                Grid.SetRow(lane, compact ? i / 2 : 0);
            }
        };
        var surface = new Grid();
        surface.Children.Add(body);
        var viewer = Ui.Scroll(surface);
        viewer.SizeChanged += (_, e) => surface.Width = e.NewSize.Width;
        viewer.VerticalContentAlignment = VerticalAlignment.Center;
        return viewer.Id("home-creating-project");
    }

    public void Render()
    {
        if (Model.Projects.Count == 0)
        {
            if (Model.ProjectDraft is not null)
            {
                // Its colors are the theme's, so another theme draws it again.
                if (draftPreview is null || draftPreviewIsDark != Ui.IsDark)
                {
                    host.Content = null;
                    foreach (var part in new FrameworkElement[] { previewName, previewHint, previewKey, previewIcon })
                        if (part.Parent is Panel panel) panel.Children.Remove(part);
                    draftPreview = DraftPreview();
                    draftPreviewIsDark = Ui.IsDark;
                }
                host.Content = draftPreview;
                UpdateDraftPreview();
                return;
            }
            host.Content = Ui.Unavailable("", L10n.Get("Home_NoProjectsTitle"), L10n.Get("Home_NoProjectsMessage"),
                Ui.Button(L10n.Get("Home_NewProject"), Model.BeginNewProject, accent: true).Id("home-new-project"));
            return;
        }
        var open = Model.Tasks.Where(task => task.Status != TaskStatus.Done).ToList();
        var overdue = open.Where(task => task.DueDate is { } due && Day.IsOverdue(due)).OrderBy(task => task.DueDate, StringComparer.Ordinal).ToList();
        var horizon = Day.EndOfWeek(Day.Now(), CultureInfo.CurrentCulture.DateTimeFormat.FirstDayOfWeek);
        var dueThisWeek = open.Where(task => task.DueDate is { } due && !Day.IsOverdue(due) && string.CompareOrdinal(due, horizon) <= 0)
            .OrderBy(task => task.DueDate, StringComparer.Ordinal).ToList();
        var inProgress = open.Where(task => task.Status == TaskStatus.Doing).ToList();

        var now = Day.Now();
        var column = Ui.Column(20,
            Ui.Column(4,
                Ui.Title(Day.Greeting(now)).Id("home-greeting"),
                Ui.Text(now.ToString("D", L10n.FormatCulture), 14, null, Ui.TextSecondary)));
        var pair = new Grid { ColumnSpacing = 16 };
        pair.ColumnDefinitions.Add(new ColumnDefinition());
        pair.ColumnDefinitions.Add(new ColumnDefinition());
        var overdueCard = TaskListCard(L10n.Get("Home_Overdue"), "", overdue.Take(8).ToList(), L10n.Get("Home_NothingOverdue")).Id("home-overdue");
        var weekCard = TaskListCard(L10n.Get("Home_DueThisWeek"), "", dueThisWeek.Take(8).ToList(), L10n.Get("Home_NothingDueThisWeek")).Id("home-due-week");
        Grid.SetColumn(weekCard, 1);
        pair.Children.Add(overdueCard);
        pair.Children.Add(weekCard);
        column.Children.Add(pair);
        column.Children.Add(TaskListCard(L10n.Get("Home_InProgress"), TaskStatus.Doing.Glyph(), inProgress.Take(10).ToList(), L10n.Get("Home_NothingInProgress")).Id("home-in-progress"));

        var tiles = new VariableSizedWrapGrid { Orientation = Orientation.Horizontal, ItemWidth = 260, ItemHeight = 112 };
        foreach (var project in Model.Projects) tiles.Children.Add(ProjectTile(project));
        column.Children.Add(Ui.Card(Ui.Column(12, CardTitle("", L10n.Get("Home_Projects")), tiles), 16).Id("home-projects"));
        column.Padding = new Thickness(32, 28, 32, 32);
        column.MaxWidth = 1100;
        column.HorizontalAlignment = HorizontalAlignment.Left;
        var offset = scroll.VerticalOffset;
        scroll.Content = column;
        host.Content = scroll;
        if (offset > 0) scroll.ChangeView(null, offset, null, true);
    }

    private static FrameworkElement CardTitle(string glyph, string title, int? count = null) =>
        Ui.Row(8, Ui.Icon(glyph, 14, Ui.TextSecondary), Ui.BodyStrong(title),
            count is { } value ? Ui.Caption(L10n.BadgeNumber(value), Ui.TextTertiary) : null);

    private FrameworkElement TaskListCard(string title, string glyph, List<TaskItem> tasks, string empty)
    {
        var column = Ui.Column(2, CardTitle(glyph, title, tasks.Count).Margin(0, 0, 0, 8));
        if (tasks.Count == 0) column.Children.Add(Ui.Text(empty, 13, null, Ui.TextTertiary).Margin(0, 4, 0, 4));
        foreach (var task in tasks) column.Children.Add(Row(task));
        return Ui.Card(column, 16);
    }

    private FrameworkElement Row(TaskItem task)
    {
        var project = Model.ProjectOf(task);
        var grid = Ui.Columns("auto,auto,*,auto,auto,auto",
            Parts.KindIcon(task.Kind, 14).Margin(0, 0, 10, 0),
            Ui.Text(L10n.Ltr(Model.Identifier(task)), 12, FontWeights.Medium, Ui.TextSecondary).Width(64),
            Ui.Text(task.Title, 14, null, task.Status == TaskStatus.Done ? Ui.TextSecondary : Ui.TextPrimary),
            task.Priority is Priority.Urgent or Priority.High ? Parts.PriorityIcon(task.Priority, done: task.Status == TaskStatus.Done).Margin(8, 0, 0, 0) : null,
            task.DueDate is { } due ? Parts.DueChip(due, task.Status == TaskStatus.Done).Margin(8, 0, 0, 0) : null,
            Parts.ProjectIcon(project, 14).Tip(project?.Name ?? "").Margin(10, 0, 0, 0));
        var row = new Border { Child = grid, Padding = new Thickness(8, 6, 8, 6), CornerRadius = new CornerRadius(4), Background = Ui.Transparent }
            .Id($"home-task-{Model.Identifier(task)}", task.Title);
        SidebarView.Hover(row, false);
        row.Tapped += (_, _) => Model.Open(task);
        row.ContextFlyout = Parts.TaskMenu(shell, task);
        return row;
    }

    private FrameworkElement ProjectTile(Project project)
    {
        var tasks = Model.TasksFor(project.Id);
        var progress = Parts.Progress(tasks);
        var content = Ui.Column(10,
            Ui.Columns("auto,*,auto",
                Parts.ProjectIcon(project, 18).Margin(0, 0, 8, 0),
                Ui.Text(project.Name, 14, FontWeights.SemiBold),
                Ui.Text(L10n.Ltr(project.Key), 11, FontWeights.SemiBold, Ui.TextTertiary)),
            Parts.ProgressBar(progress.Fraction, Ui.Solid(Ui.Token(project.Color))),
            Ui.Columns("*,auto", Ui.Caption(L10n.Format("Home_OpenCount", L10n.Number(progress.Total - progress.Done))), Ui.Caption(progress.Percent)));
        var button = new Button
        {
            Content = content,
            HorizontalAlignment = HorizontalAlignment.Stretch,
            VerticalAlignment = VerticalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            VerticalContentAlignment = VerticalAlignment.Top,
            Padding = new Thickness(14, 12, 14, 12),
            Margin = new Thickness(0, 0, 12, 12),
        }.Id($"home-project-{project.Key}", project.Name);
        button.Click += (_, _) => Model.Pager.Show(project.Id, Model);
        button.ContextFlyout = Parts.ProjectMenu(shell, project);
        return button;
    }
}
