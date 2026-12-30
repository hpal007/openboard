using System.Globalization;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using OpenBoard.Core;
using Windows.System;

namespace OpenBoard.App;

public sealed class SearchPalette
{
    private enum Section { Projects, Tasks, Modules, Labels, Actions, Settings }

    private sealed record Item(string Id, Section Section, Project? Project = null, TaskItem? Task = null, Module? Module = null, TaskLabel? Label = null, PaletteCommand? Command = null, SettingEntry? Setting = null);

    private readonly MainWindow shell;
    private readonly Button titleBarButton;
    private readonly FontIcon titleSearchIcon = Ui.Icon("", 12).Margin(0, 0, 10, 0);
    private readonly TextBlock titleSearchPrompt = Ui.Text(L10n.Get("Search_Prompt"), 13);
    private readonly TextBlock titleSearchShortcut = Ui.Text("Ctrl+K", 12).Margin(16, 0, 0, 0);
    private readonly Grid layer = new() { Visibility = Visibility.Collapsed };
    private readonly Border scrim = new() { Background = Ui.Smoke };
    private readonly Border panel = new();
    private readonly FontIcon searchIcon = Ui.Icon("", 16).Margin(4, 0, 6, 0);
    private readonly List<TextBlock> footerHints = new();
    private readonly List<Border> dividers = new();
    private readonly TextBox field = new() { PlaceholderText = L10n.Get("Search_Prompt"), FontSize = 16, BorderThickness = new Thickness(0), Background = Ui.Transparent };
    private readonly StackPanel list = new() { Spacing = 1, Padding = new Thickness(6) };
    private readonly ScrollViewer scroll = new() { MaxHeight = 420 };
    private readonly TextBlock empty = Ui.Text("", 14);
    private List<Item> results = new();
    private string? highlighted;
    private bool actionsFirst;
    private bool shown;
    private bool attached;
    private int transitionToken;
    private Control? previousFocus;

    private AppModel Model => shell.Model;
    private static string TitleSearchTip => L10n.Get("Search_Prompt") + " (Ctrl+K)";

    public SearchPalette(MainWindow shell)
    {
        this.shell = shell;
        titleSearchPrompt.TextTrimming = TextTrimming.CharacterEllipsis;
        titleSearchShortcut.FlowDirection = FlowDirection.LeftToRight;
        titleBarButton = new Button
        {
            Content = Ui.Columns("auto,*,auto", titleSearchIcon, titleSearchPrompt, titleSearchShortcut),
            MaxWidth = 360,
            MinWidth = 36,
            Height = 32,
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            Padding = new Thickness(12, 0, 12, 0),
            Margin = new Thickness(8, 0, 8, 0),
            VerticalAlignment = VerticalAlignment.Center,
        }.Tip(TitleSearchTip).Id("titlebar-search", L10n.Get("Common_Search"));
        titleBarButton.SizeChanged += (_, e) => UpdateTitleSearchLayout(e.NewSize.Width);
        titleBarButton.Click += (_, _) => Model.IsSearching = true;

        var isComposing = Ui.TrackComposition(field, () =>
        {
            if (Model.SearchQuery != field.Text) Model.SearchQuery = field.Text;
            if (shown) Refresh();
        });
        field.Id("search-field");
        field.TextChanged += (_, _) =>
        {
            if (isComposing()) return;
            if (Model.SearchQuery != field.Text) Model.SearchQuery = field.Text;
            if (shown) Refresh();
        };
        layer.TabFocusNavigation = KeyboardNavigationMode.Cycle;
        layer.AddHandler(UIElement.KeyDownEvent, new KeyEventHandler((_, e) =>
        {
            if (isComposing()) return;
            switch (e.Key)
            {
                case VirtualKey.Down: Move(1); e.Handled = true; break;
                case VirtualKey.Up: Move(-1); e.Handled = true; break;
                case VirtualKey.Enter when ReferenceEquals(FocusManager.GetFocusedElement(layer.XamlRoot), field):
                    if ((results.FirstOrDefault(item => item.Id == highlighted) ?? results.FirstOrDefault()) is { } chosen) Open(chosen);
                    e.Handled = true;
                    break;
                case VirtualKey.Escape: Close(); e.Handled = true; break;
            }
        }), true);
        var top = Ui.Columns("auto,*", searchIcon, field);
        top.Margin = new Thickness(10, 8, 10, 8);
        scroll.Content = list;
        var footer = Ui.Columns("auto,auto,auto,*,auto",
            Hint("Search_HintMove"), Hint("Search_HintOpen"), Hint("Search_HintClose"), null, Hint("Search_HintScope", right: true));
        footer.Margin = new Thickness(14, 8, 14, 8);
        var topDivider = new Border { Height = 1, Background = Ui.Divider };
        var bottomDivider = new Border { Height = 1, Background = Ui.Divider };
        dividers.Add(topDivider);
        dividers.Add(bottomDivider);
        var column = Ui.Column(0, top, topDivider, scroll, empty, bottomDivider, footer);
        panel.Child = column;
        panel.Width = 600;
        layer.SizeChanged += (_, e) => ResizePanel(e.NewSize.Width, e.NewSize.Height);
        panel.CornerRadius = new CornerRadius(8);
        panel.BorderThickness = new Thickness(1);
        panel.HorizontalAlignment = HorizontalAlignment.Center;
        panel.VerticalAlignment = VerticalAlignment.Top;
        panel.Margin = new Thickness(0, 70, 0, 0);
        panel.Shadow = new ThemeShadow();
        panel.Translation = new System.Numerics.Vector3(0, 0, 48);
        panel.Id("search-palette", L10n.Get("Search_AccessibleName"));

        scrim.Tapped += (_, _) =>
        {
            if (shell.Settings.Bool(SettingKey.DismissDialogsOnOutsideClick)) Close();
        };
        layer.Children.Add(scrim);
        layer.Children.Add(panel);
    }

    private TextBlock Hint(string key, bool right = false)
    {
        var hint = Ui.Caption(L10n.Get(key), Ui.TextTertiary).Margin(0, 0, right ? 0 : 14, 0);
        hint.Tag = key;
        footerHints.Add(hint);
        return hint;
    }

    private void UpdateTitleSearchLayout(double width)
    {
        if (width <= 0) return;
        var iconOnly = width < 120;
        titleSearchPrompt.Visibility = iconOnly ? Visibility.Collapsed : Visibility.Visible;
        titleSearchShortcut.Visibility = width < 210 ? Visibility.Collapsed : Visibility.Visible;
        titleSearchPrompt.Text = L10n.Get(width < (L10n.IsPseudo ? 340 : 295) ? "Search_ShortPrompt" : "Search_Prompt");
        titleSearchIcon.Margin = iconOnly ? new Thickness(0) : new Thickness(0, 0, 8, 0);
        titleBarButton.HorizontalContentAlignment = iconOnly ? HorizontalAlignment.Center : HorizontalAlignment.Stretch;
        titleBarButton.Padding = iconOnly ? new Thickness(8, 0, 8, 0) : new Thickness(10, 0, 10, 0);
    }

    public void ApplyLanguage()
    {
        UpdateTitleSearchLayout(titleBarButton.ActualWidth);
        field.PlaceholderText = L10n.Get("Search_Prompt");
        titleBarButton.Tip(TitleSearchTip).Id("titlebar-search", L10n.Get("Common_Search"));
        panel.Id("search-palette", L10n.Get("Search_AccessibleName"));
        foreach (var hint in footerHints)
        {
            if (hint.Tag is string key) hint.Text = L10n.Get(key);
        }
        if (shown) Refresh();
    }

    public Button TitleBarButton() => titleBarButton;

    private void ResizePanel(double width, double height)
    {
        panel.Width = Math.Clamp(width - 32, 0, Ui.UsesTintedOverlays ? 640 : 600);
        var preferredTop = Ui.UsesTintedOverlays ? 108.0 : 70.0;
        var top = height > 0 ? Math.Min(preferredTop, Math.Max(24, height * 0.12)) : preferredTop;
        panel.Margin = new Thickness(0, top, 0, 0);
        if (height > 0) scroll.MaxHeight = Math.Clamp(height - top - 140, 160, 420);
    }

    public void UpdateTitleBarAppearance()
    {
        titleSearchIcon.Foreground = Ui.TextSecondary;
        titleSearchPrompt.Foreground = Ui.TextSecondary;
        titleSearchShortcut.Foreground = Ui.TextTertiary;
        titleBarButton.Background = Ui.SubtleSecondary;
        titleBarButton.BorderBrush = Ui.CardStroke;
    }

    public void Sync()
    {
        if (!attached)
        {
            attached = true;
            Grid.SetRowSpan(layer, 2);
            Canvas.SetZIndex(layer, 50);
            shell.Root.Children.Add(layer);
        }
        if (Model.IsSearching == shown) return;
        shown = Model.IsSearching;
        var token = ++transitionToken;
        if (!shown)
        {
            if (Model.OpenPresentation is null)
            {
                if (previousFocus is not { IsLoaded: true } target || !target.Focus(FocusState.Programmatic))
                    titleBarButton.Focus(FocusState.Programmatic);
            }
            previousFocus = null;
            Motion.OverlayOut(panel, scrim, () =>
            {
                if (!shown && token == transitionToken) layer.Visibility = Visibility.Collapsed;
            });
            return;
        }
        layer.Visibility = Visibility.Visible;
        previousFocus = FocusManager.GetFocusedElement(layer.XamlRoot) as Control;
        ResizePanel(layer.ActualWidth, layer.ActualHeight);
        searchIcon.Foreground = Ui.TextSecondary;
        foreach (var hint in footerHints) hint.Foreground = Ui.TextTertiary;
        foreach (var divider in dividers) divider.Background = Ui.Divider;
        panel.Background = Ui.OverlayBackground();
        panel.CornerRadius = new CornerRadius(Ui.UsesTintedOverlays ? 16 : 8);
        panel.BorderBrush = Ui.SurfaceStroke;
        field.Text = Model.SearchQuery;
        Refresh();
        field.Focus(FocusState.Programmatic);
        field.SelectAll();
        Motion.OverlayIn(panel, scrim);
    }

    private void Close() => Model.IsSearching = false;

    private void Refresh()
    {
        var query = field.Text.Trim();
        var items = new List<Item>();
        if (query.Length == 0)
        {
            items.AddRange(Model.Projects.Select(project => new Item("p-" + project.Id, Section.Projects, Project: project)));
        }
        else
        {
            var found = Model.SearchAll(query);
            items.AddRange(found.Projects.Select(project => new Item("p-" + project.Id, Section.Projects, Project: project)));
            items.AddRange(Model.SearchLabels(query).Select(label => new Item("l-" + label.Id, Section.Labels, Label: label)));
            items.AddRange(found.Tasks.Select(task => new Item("t-" + task.Id, Section.Tasks, Task: task)));
            items.AddRange(found.Modules.Select(module => new Item("m-" + module.Id, Section.Modules, Module: module)));
        }
        var words = PaletteCommand.Words(query);
        var commands = PaletteCommand.Available(Model);
        var matching = words.Length == 0
            ? commands.Where(command => command.Id is "new-task" or "new-project").ToList()
            : commands.Where(command => command.Matches(words)).Take(8).ToList();
        items.AddRange(matching.Select(command => new Item("a-" + command.Id, Section.Actions, Command: command)));
        if (query.Length > 0)
        {
            items.AddRange(SettingEntry.Matching(query).Take(6).Select(entry => new Item("s-" + entry.Id, Section.Settings, Setting: entry)));
        }
        actionsFirst = words.Length > 0 && matching.Any(command =>
            command.Title.ToLowerInvariant().Split(' ').FirstOrDefault()?.StartsWith(words[0], StringComparison.Ordinal) == true);
        results = items.OrderBy(item => Order(item.Section)).ToList();
        highlighted = results.FirstOrDefault()?.Id;
        Render();
    }

    private int Order(Section section) => actionsFirst && section == Section.Actions ? -1 : (int)section;

    private void Render()
    {
        list.Children.Clear();
        empty.Visibility = results.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        empty.Text = field.Text.Length == 0 ? L10n.Get("Search_TypeToSearch") : L10n.Format("Search_NoMatches", field.Text);
        empty.Foreground = Ui.TextSecondary;
        empty.HorizontalAlignment = HorizontalAlignment.Center;
        empty.Margin = new Thickness(0, 28, 0, 28);
        scroll.Visibility = results.Count == 0 ? Visibility.Collapsed : Visibility.Visible;
        Section? last = null;
        foreach (var item in results)
        {
            if (item.Section != last)
            {
                last = item.Section;
                var title = item.Section switch
                {
                    Section.Projects => L10n.Get("Search_SectionProjects"),
                    Section.Tasks => L10n.Get("Search_SectionTasks"),
                    Section.Labels => L10n.Get("Search_SectionLabels"),
                    Section.Modules => L10n.Get("Search_SectionModules"),
                    Section.Actions => L10n.Get("Search_SectionActions"),
                    _ => L10n.Get("Search_SectionSettings"),
                };
                list.Children.Add(Ui.Text(title, 12, FontWeights.SemiBold, Ui.TextSecondary).Margin(10, 8, 0, 2));
            }
            list.Children.Add(Row(item));
        }
    }

    private FrameworkElement Row(Item item)
    {
        FrameworkElement content = item switch
        {
            { Project: { } project } => Ui.Columns("auto,*,auto",
                Parts.ProjectIcon(project, 18).Margin(0, 0, 10, 0),
                Ui.Text(project.Name, 14),
                Ui.Text(L10n.Ltr(project.Key), 12, FontWeights.SemiBold, Ui.TextSecondary)),
            { Task: { } task } => Ui.Columns("auto,auto,*,auto,auto",
                Parts.KindIcon(task.Kind, 14).Margin(0, 0, 10, 0),
                Ui.Text(L10n.Ltr(Model.Identifier(task)), 12, FontWeights.Medium, Ui.TextSecondary).Width(64),
                Strike(Ui.Text(task.Title, 14), task.Status == TaskStatus.Done),
                Parts.StatusIcon(task.Status).Margin(8, 0, 8, 0),
                ProjectBadge(Model.ProjectOf(task))),
            { Label: { } label } => Ui.Columns("auto,*,auto",
                Ui.Dot(Ui.Token(label.Color), 9).Width(18).Margin(0, 0, 10, 0),
                Ui.Text(label.Name, 14), ProjectBadge(Model.ProjectWithId(label.ProjectId))),
            { Module: { } module } => Ui.Columns("auto,*,auto",
                Ui.Icon("", 14, Ui.TextSecondary).Width(18).Margin(0, 0, 10, 0),
                Ui.Text(module.Name, 14),
                ProjectBadge(Model.ProjectWithId(module.ProjectId))),
            { Command: { } command } => Ui.Columns("auto,*,auto",
                Ui.Icon(command.Glyph, 14, Ui.TextSecondary).Width(18).Margin(0, 0, 10, 0),
                Ui.Text(command.Title, 14),
                command.Shortcut is { } shortcut ? new TextBlock { Text = shortcut, FontSize = 12, Foreground = Ui.TextSecondary, FlowDirection = FlowDirection.LeftToRight, VerticalAlignment = VerticalAlignment.Center } : null),
            { Setting: { } setting } => Ui.Columns("auto,*,auto",
                Ui.Icon(SettingEntry.PaneGlyph(setting.Pane), 14, Ui.TextSecondary).Width(18).Margin(0, 0, 10, 0),
                Ui.Text(setting.Title, 14),
                setting.IsPane ? null : Ui.Text(setting.Location, 12, null, Ui.TextSecondary)),
            _ => new Grid(),
        };
        var row = new Button
        {
            Content = content,
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            BorderThickness = new Thickness(0),
            Padding = new Thickness(10, 7, 10, 7),
            CornerRadius = new CornerRadius(4),
            Background = item.Id == highlighted ? Ui.Solid(Ui.AccentColor with { A = 0x30 }) : Ui.Transparent,
        }.Id("search-" + item.Id);
        row.Click += (_, _) => Open(item);
        row.PointerEntered += (_, _) =>
        {
            if (highlighted == item.Id) return;
            highlighted = item.Id;
            foreach (var child in list.Children.OfType<Button>())
            {
                child.Background = Microsoft.UI.Xaml.Automation.AutomationProperties.GetAutomationId(child) == "search-" + highlighted ? Ui.Solid(Ui.AccentColor with { A = 0x30 }) : Ui.Transparent;
            }
        };
        return row;
    }

    private static TextBlock Strike(TextBlock block, bool done)
    {
        if (done)
        {
            block.TextDecorations = Windows.UI.Text.TextDecorations.Strikethrough;
            block.Foreground = Ui.TextSecondary;
        }
        return block;
    }

    private static FrameworkElement? ProjectBadge(Project? project) => project is null ? null :
        Ui.Row(5, Parts.ProjectIcon(project, 14), Ui.Caption(project.Name));

    private void Move(int step)
    {
        if (results.Count == 0) return;
        var index = results.FindIndex(item => item.Id == highlighted);
        highlighted = results[Math.Clamp(index + step, 0, results.Count - 1)].Id;
        UpdateHighlight();
        list.Children.OfType<FrameworkElement>().FirstOrDefault(child => Microsoft.UI.Xaml.Automation.AutomationProperties.GetAutomationId(child) == "search-" + highlighted)?.StartBringIntoView();
    }

    private void UpdateHighlight()
    {
        var active = Ui.Solid(Ui.AccentColor with { A = 0x30 });
        foreach (var child in list.Children.OfType<Button>())
        {
            child.Background = Microsoft.UI.Xaml.Automation.AutomationProperties.GetAutomationId(child) == "search-" + highlighted ? active : Ui.Transparent;
        }
    }

    private void Open(Item item)
    {
        Close();
        switch (item)
        {
            case { Project: { } project }:
                Model.Pager.Show(project.Id, Model);
                break;
            case { Task: { } task }:
                Model.Open(task);
                break;
            case { Label: { } label }:
                Model.Destination = Destination.Project(label.ProjectId);
                Model.ShowWorkItems(label: label);
                break;
            case { Module: { } module }:
                Model.Destination = Destination.Project(module.ProjectId);
                Model.ShowWorkItems(module);
                break;
            case { Command: { } command }:
                command.Run(Model);
                break;
            case { Setting: { } setting }:
                shell.OpenSettings(setting.Pane, setting.IsPane ? null : setting.Id);
                break;
        }
    }
}
