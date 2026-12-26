using System.Globalization;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using OpenBoard.Core;

namespace OpenBoard.App;

public sealed class HomeView
{
    private readonly MainWindow shell;
    private readonly ScrollViewer scroll = new() { HorizontalScrollMode = ScrollMode.Disabled };
    private readonly ContentControl host = new() { HorizontalContentAlignment = HorizontalAlignment.Stretch, VerticalContentAlignment = VerticalAlignment.Stretch };

    public FrameworkElement Element => host;
    private AppModel Model => shell.Model;

    public HomeView(MainWindow shell)
    {
        this.shell = shell;
        host.Id("home");
    }

    public void Render()
    {
        if (Model.Projects.Count == 0)
        {
            host.Content = Ui.Unavailable("", "No Projects Yet", "Create a project to start planning, or import data with File › Import.",
                Ui.Button("New Project", Model.BeginNewProject, accent: true).Id("home-new-project"));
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
                Ui.Text(now.ToString("D", CultureInfo.CurrentCulture), 14, null, Ui.TextSecondary)));
        var pair = new Grid { ColumnSpacing = 16 };
        pair.ColumnDefinitions.Add(new ColumnDefinition());
        pair.ColumnDefinitions.Add(new ColumnDefinition());
        var overdueCard = TaskListCard("Overdue", "", overdue.Take(8).ToList(), "Nothing overdue.").Id("home-overdue");
        var weekCard = TaskListCard("Due this week", "", dueThisWeek.Take(8).ToList(), "Nothing due this week.").Id("home-due-week");
        Grid.SetColumn(weekCard, 1);
        pair.Children.Add(overdueCard);
        pair.Children.Add(weekCard);
        column.Children.Add(pair);
        column.Children.Add(TaskListCard("In progress", TaskStatus.Doing.Glyph(), inProgress.Take(10).ToList(), "Nothing in progress.").Id("home-in-progress"));

        var tiles = new VariableSizedWrapGrid { Orientation = Orientation.Horizontal, ItemWidth = 260, ItemHeight = 112 };
        foreach (var project in Model.Projects) tiles.Children.Add(ProjectTile(project));
        column.Children.Add(Ui.Card(Ui.Column(12, CardTitle("", "Projects"), tiles), 16).Id("home-projects"));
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
            count is { } value ? Ui.Caption(value.ToString(CultureInfo.InvariantCulture), Ui.TextTertiary) : null);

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
            Ui.Text(Model.Identifier(task), 12, FontWeights.Medium, Ui.TextSecondary).Width(64),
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
                Ui.Text(project.Key, 11, FontWeights.SemiBold, Ui.TextTertiary)),
            Parts.ProgressBar(progress.Fraction, Ui.Solid(Ui.Token(project.Color))),
            Ui.Columns("*,auto", Ui.Caption($"{progress.Total - progress.Done} open"), Ui.Caption(progress.Percent)));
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
