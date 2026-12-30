using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using OpenBoard.Core;
using Windows.System;

namespace OpenBoard.App;

public static class ProjectList
{
    public const double Width = 300;

    public static FrameworkElement Build(MainWindow shell)
    {
        var model = shell.Model;
        var openCounts = model.Projects.ToDictionary(project => project.Id,
            project => model.TasksFor(project.Id).Count(task => task.Status != TaskStatus.Done));
        var filter = new TextBox { PlaceholderText = L10n.Get("ProjectList_FilterPlaceholder") }.Id("project-list-filter");
        var rows = new StackPanel { Spacing = 1, Padding = new Thickness(6) };
        var scroll = new ScrollViewer { Content = rows, MaxHeight = 420 };
        var highlighted = model.SpaceId ?? model.Projects.FirstOrDefault()?.Id;
        var shown = new List<Project>();

        void Close() => model.IsShowingProjectList = false;
        void Open(string id)
        {
            Close();
            model.Pager.Show(id, model);
        }

        void Render()
        {
            var words = PaletteCommand.Words(filter.Text);
            shown = model.Projects.Where(project =>
            {
                var text = $"{project.Name} {project.Key}".ToLowerInvariant();
                return words.All(text.Contains);
            }).ToList();
            if (!shown.Any(project => project.Id == highlighted)) highlighted = shown.FirstOrDefault()?.Id;
            rows.Children.Clear();
            if (shown.Count == 0)
            {
                rows.Children.Add(Ui.Text(L10n.Format("ProjectList_NoMatches", filter.Text), 13, null, Ui.TextSecondary).Center().Margin(0, 20, 0, 20));
                return;
            }
            foreach (var project in shown)
            {
                var isCurrent = project.Id == model.SpaceId && model.ProjectDraft is null;
                var count = openCounts.GetValueOrDefault(project.Id);
                var row = new Border
                {
                    Height = 32,
                    Padding = new Thickness(8, 0, 8, 0),
                    CornerRadius = new CornerRadius(4),
                    Background = project.Id == highlighted ? Ui.Solid(Ui.AccentColor with { A = 0x30 }) : Ui.Transparent,
                    Child = Ui.Columns("auto,*,auto,auto",
                        Parts.ProjectIcon(project, 18).Margin(0, 0, 8, 0),
                        Ui.Text(project.Name, 14, isCurrent ? FontWeights.SemiBold : FontWeights.Normal),
                        count > 0 ? Ui.Caption(L10n.BadgeNumber(count)).Tip(L10n.Plural("Count_OpenWorkItems", count)).Margin(6, 0, 8, 0) : null,
                        Ui.Text(L10n.Ltr(project.Key), 12, FontWeights.Medium, Ui.TextTertiary)),
                }.Id($"project-list-{project.Key}", project.Name);
                row.Tapped += (_, _) => Open(project.Id);
                row.PointerEntered += (_, _) =>
                {
                    if (highlighted == project.Id) return;
                    highlighted = project.Id;
                    Render();
                };
                row.ContextFlyout = Parts.ProjectMenu(shell, project);
                rows.Children.Add(row);
            }
        }

        void Move(int step)
        {
            if (shown.Count == 0) return;
            var index = shown.FindIndex(project => project.Id == highlighted);
            highlighted = shown[Math.Clamp(index + step, 0, shown.Count - 1)].Id;
            Render();
            var row = rows.Children.OfType<FrameworkElement>().FirstOrDefault(item => Microsoft.UI.Xaml.Automation.AutomationProperties.GetAutomationId(item) == $"project-list-{shown.First(p => p.Id == highlighted).Key}");
            row?.StartBringIntoView();
        }

        var isComposing = Ui.TrackComposition(filter, Render);
        filter.TextChanged += (_, _) =>
        {
            if (!isComposing()) Render();
        };
        filter.KeyDown += (_, e) =>
        {
            if (isComposing()) return;
            switch (e.Key)
            {
                case VirtualKey.Down: Move(1); e.Handled = true; break;
                case VirtualKey.Up: Move(-1); e.Handled = true; break;
                case VirtualKey.Enter:
                    if (highlighted is { } id && shown.Any(project => project.Id == id)) Open(id);
                    e.Handled = true;
                    break;
                case VirtualKey.Escape: Close(); e.Handled = true; break;
            }
        };
        filter.Loaded += (_, _) => filter.Focus(FocusState.Programmatic);
        Render();

        var manage = Ui.Button(L10n.Get("Cmd_ManageProjects"), () => model.IsManagingProjects = true).Id("project-list-manage");
        var add = Ui.Button(L10n.Get("Home_NewProject"), () =>
        {
            Close();
            model.BeginNewProject();
        }).Id("project-list-new");
        var footer = Ui.Columns("auto,*,auto", manage, null, add);
        footer.Margin = new Thickness(10);
        var root = Ui.Column(0,
            new Border { Child = filter, Padding = new Thickness(10) },
            new Border { Height = 1, Background = Ui.Divider },
            scroll,
            new Border { Height = 1, Background = Ui.Divider },
            footer);
        root.Width = Width;
        root.Id("project-list", L10n.Get("ProjectList_AccessibleName"));
        return root;
    }
}
