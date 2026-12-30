using System.Globalization;
using System.Runtime.InteropServices;
using Microsoft.UI.Text;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.Win32;
using OpenBoard.Core;
using Windows.Graphics;
using Windows.System;
using Windows.ApplicationModel.DataTransfer;

namespace OpenBoard.App;

public sealed class SettingsWindow : Window
{
    private readonly MainWindow shell;
    private readonly Grid root = new();
    private readonly ColumnDefinition titleBarStartInset = new() { Width = new GridLength(0) };
    private readonly ColumnDefinition titleBarEndInset = new() { Width = new GridLength(140) };
    private readonly NavigationView navigation = new()
    {
        PaneDisplayMode = NavigationViewPaneDisplayMode.Left,
        IsBackButtonVisible = NavigationViewBackButtonVisible.Collapsed,
        IsSettingsVisible = false,
        IsPaneToggleButtonVisible = false,
        OpenPaneLength = 220,
    };
    private readonly ScrollViewer page = new()
    {
        Padding = new Thickness(36, 8, 36, 36),
        HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
        HorizontalScrollMode = ScrollMode.Disabled,
        HorizontalContentAlignment = HorizontalAlignment.Left,
    };
    private readonly Image titleBarIcon = new() { Width = 16, Height = 16 };
    private readonly TextBlock caption = Ui.Caption(L10n.Get("Settings_Caption"));
    private readonly TextBox searchBox = new() { PlaceholderText = L10n.Get("Settings_SearchPlaceholder") };
    private readonly InfoBar errorBar = new()
    {
        Severity = InfoBarSeverity.Error,
        IsClosable = true,
        MaxWidth = 520,
        Title = "Something went wrong",
        HorizontalAlignment = HorizontalAlignment.Center,
        VerticalAlignment = VerticalAlignment.Top,
        Margin = new Thickness(0, 8, 0, 0),
        IsOpen = false,
        Visibility = Visibility.Collapsed,
    };
    private readonly Dictionary<string, Border> settingCards = new();
    private readonly DispatcherTimer highlightTimer = new() { Interval = TimeSpan.FromMilliseconds(1800) };
    private SettingsTab? renderedTab;
    private string? revealedSettingId;
    private bool suppressSearch;
    private bool closed;

    private AppSettings Settings => shell.Settings;
    private AppModel Model => shell.Model;

    internal bool IsVisibleForErrors
    {
        get
        {
            if (closed) return false;
            try { return AppWindow.IsVisible; }
            catch (COMException) { return false; }
        }
    }

    internal void ShowError(string message)
    {
        errorBar.Message = message;
        errorBar.Visibility = Visibility.Visible;
        errorBar.IsOpen = true;
    }

    public SettingsWindow(MainWindow shell)
    {
        this.shell = shell;
        Title = L10n.Get("Settings_WindowTitle");
        ExtendsContentIntoTitleBar = true;
        SystemBackdrop = new MicaBackdrop();
        var owned = WindowSizing.AttachOwner(this, shell);
        if (OwnedWindowPolicy.ShouldHideFromSwitchers(owned))
        {
            AppWindow.IsShownInSwitchers = false;
        }
        AppIcon.Apply(this, Settings);
        PlaceDefault();

        root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(48) });
        root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        titleBarIcon.Source = AppIcon.Source(Settings);
        var titleBar = Ui.Row(12, titleBarIcon, caption);
        titleBar.Margin = new Thickness(16, 0, 16, 0);
        titleBar.VerticalAlignment = VerticalAlignment.Center;
        var drag = new Grid { Background = Ui.Transparent };
        drag.ColumnDefinitions.Add(titleBarStartInset);
        drag.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        drag.ColumnDefinitions.Add(titleBarEndInset);
        Grid.SetColumn(titleBar, 1);
        drag.Children.Add(titleBar);
        drag.SizeChanged += (_, _) => UpdateTitleBarInsets();
        root.Children.Add(drag);
        SetTitleBar(drag);

        searchBox.Id("settings-search", L10n.Get("Settings_SearchPlaceholder"));
        searchBox.Margin = new Thickness(12, 8, 12, 8);
        var isSearchComposing = Ui.TrackComposition(searchBox, () =>
        {
            if (!suppressSearch) Render();
        });
        searchBox.TextChanged += (_, _) =>
        {
            if (suppressSearch || isSearchComposing()) return;
            Render();
        };
        searchBox.KeyDown += (_, e) =>
        {
            if (isSearchComposing()) return;
            if (e.Key == VirtualKey.Enter)
            {
                var first = SettingEntry.Matching(searchBox.Text).FirstOrDefault();
                if (first is not null)
                {
                    Reveal(first.Pane, first.IsPane ? null : first.Id);
                    e.Handled = true;
                }
            }
            else if (e.Key == VirtualKey.Escape && searchBox.Text.Length > 0)
            {
                searchBox.Text = "";
                e.Handled = true;
            }
        };
        root.AddHandler(UIElement.KeyDownEvent, new KeyEventHandler((_, e) =>
        {
            if (e.Key != VirtualKey.Escape || e.Handled) return;
            if (searchBox.Text.Length > 0)
            {
                searchBox.Text = "";
                e.Handled = true;
                return;
            }
            e.Handled = true;
            Close();
        }), true);
        navigation.PaneHeader = searchBox;
        highlightTimer.Tick += (_, _) =>
        {
            highlightTimer.Stop();
            if (revealedSettingId is null) return;
            revealedSettingId = null;
            Render();
        };

        foreach (var tab in Enum.GetValues<SettingsTab>())
        {
            navigation.MenuItems.Add(new NavigationViewItem { Content = tab.Title(), Icon = new FontIcon { Glyph = SettingEntry.PaneGlyph(tab) }, Tag = tab }
                .Id($"settings-tab-{tab.ToString().ToLowerInvariant()}"));
        }
        navigation.Content = page;
        page.SizeChanged += (_, _) => FitPageColumn();
        navigation.SelectionChanged += (_, e) =>
        {
            if (e.SelectedItem is NavigationViewItem { Tag: SettingsTab tab })
            {
                if (searchBox.Text.Length > 0)
                {
                    suppressSearch = true;
                    searchBox.Text = "";
                    suppressSearch = false;
                }
                Settings.Set(SettingKey.SettingsTab, tab);
                Render();
            }
        };
        Grid.SetRow(navigation, 1);
        root.Children.Add(navigation);
        errorBar.Id("settings-error-bar");
        errorBar.Closed += (_, _) => errorBar.Visibility = Visibility.Collapsed;
        Grid.SetRow(errorBar, 1);
        Canvas.SetZIndex(errorBar, 100);
        root.Children.Add(errorBar);
        root.Id("settings-window", L10n.Get("Settings_WindowTitle"));
        root.RequestedTheme = shell.Root.RequestedTheme;
        root.FlowDirection = L10n.IsRtl ? FlowDirection.RightToLeft : FlowDirection.LeftToRight;
        var find = new KeyboardAccelerator { Key = VirtualKey.F, Modifiers = VirtualKeyModifiers.Control };
        find.Invoked += (_, e) =>
        {
            e.Handled = true;
            searchBox.Focus(FocusState.Programmatic);
            searchBox.SelectAll();
        };
        root.KeyboardAccelerators.Add(find);
        Content = root;
        var current = Settings.Choice(SettingKey.SettingsTab, SettingsTab.General);
        navigation.SelectedItem = navigation.MenuItems.OfType<NavigationViewItem>().First(item => (SettingsTab)item.Tag == current);
        Settings.Changed += OnSettingChanged;
        root.ActualThemeChanged += (_, _) => Render();
        root.Loaded += (_, _) =>
        {
            UpdateTitleBarInsets();
            Render();
        };
        Closed += (_, _) =>
        {
            closed = true;
            highlightTimer.Stop();
            Settings.Changed -= OnSettingChanged;
            if (!shell.IsClosing) shell.Activate();
        };
    }

    public void PlaceDefault() => WindowSizing.PlaceSettings(this, shell);

    public void Reveal(SettingsTab tab, string? settingId = null)
    {
        if (searchBox.Text.Length > 0)
        {
            suppressSearch = true;
            searchBox.Text = "";
            suppressSearch = false;
        }
        Settings.Set(SettingKey.SettingsTab, tab);
        revealedSettingId = settingId;
        var item = navigation.MenuItems.OfType<NavigationViewItem>().FirstOrDefault(candidate => (SettingsTab)candidate.Tag == tab);
        if (item is not null && !ReferenceEquals(navigation.SelectedItem, item))
        {
            navigation.SelectedItem = item;
        }
        else
        {
            Render();
        }
        highlightTimer.Stop();
        if (settingId is not null)
        {
            highlightTimer.Start();
            DispatcherQueue.TryEnqueue(() =>
            {
                if (settingCards.TryGetValue(settingId, out var card)) card.StartBringIntoView();
            });
        }
    }

    private void UpdateTitleBarInsets()
    {
        var scale = Content?.XamlRoot?.RasterizationScale ?? 1.0;
        if (scale <= 0) scale = 1.0;
        var left = AppWindow.TitleBar.LeftInset / scale;
        var right = AppWindow.TitleBar.RightInset / scale;
        var rtl = root.FlowDirection == FlowDirection.RightToLeft;
        if (left <= 0 && right <= 0)
        {
            if (rtl) left = 140; else right = 140;
        }
        titleBarStartInset.Width = new GridLength(rtl ? right : left);
        titleBarEndInset.Width = new GridLength(rtl ? left : right);
    }

    public void ApplyLanguage()
    {
        var windowTitle = L10n.Get("Settings_WindowTitle");
        Title = windowTitle;
        root.Id("settings-window", windowTitle);
        caption.Text = L10n.Get("Settings_Caption");
        searchBox.PlaceholderText = L10n.Get("Settings_SearchPlaceholder");
        searchBox.Id("settings-search", L10n.Get("Settings_SearchPlaceholder"));
        root.FlowDirection = L10n.IsRtl ? FlowDirection.RightToLeft : FlowDirection.LeftToRight;
        UpdateTitleBarInsets();
        foreach (var item in navigation.MenuItems.OfType<NavigationViewItem>())
        {
            if (item.Tag is SettingsTab tab) item.Content = tab.Title();
        }
        Render();
    }

    private void OnSettingChanged(string key)
    {
        if (key == SettingKey.Appearance) root.RequestedTheme = shell.Root.RequestedTheme;
        if (key == SettingKey.AppLanguage)
        {
            DispatcherQueue.TryEnqueue(ApplyLanguage);
            return;
        }
        if (key is SettingKey.AppIcon or SettingKey.AppIconLook)
        {
            AppIcon.Apply(this, Settings);
            titleBarIcon.Source = AppIcon.Source(Settings);
        }
        if (key is SettingKey.LastBackupAt or SettingKey.BoardPrefs || BoardSettings.IsKey(key))
            DispatcherQueue.TryEnqueue(Render);
    }

    private void Render()
    {
        var previous = Ui.IsDark;
        Ui.IsDark = root.ActualTheme == ElementTheme.Dark;
        try
        {
            caption.Foreground = Ui.TextPrimary;
            AppWindow.TitleBar.ButtonForegroundColor = Ui.TextPrimaryColor;
            AppWindow.TitleBar.ButtonHoverForegroundColor = Ui.TextPrimaryColor;
            AppWindow.TitleBar.ButtonInactiveForegroundColor = Ui.TextPrimaryColor;
            RenderPage();
        }
        finally
        {
            Ui.IsDark = previous;
        }
    }

    private void RenderPage()
    {
        settingCards.Clear();
        var query = searchBox.Text.Trim();
        if (query.Length > 0)
        {
            RenderSearchResults(query);
            return;
        }
        var tab = Settings.Choice(SettingKey.SettingsTab, SettingsTab.General);
        var column = Ui.Column(4, Ui.Title(tab.Title()).Margin(0, 0, 0, 20));
        column.MaxWidth = 1000;
        foreach (var element in tab switch
        {
            SettingsTab.General => General(),
            SettingsTab.Appearance => Appearance(),
            SettingsTab.Sidebar => SidebarPage(),
            SettingsTab.Board => Board(),
            SettingsTab.Data => Data(),
            SettingsTab.Connectors => new FrameworkElement[] { new ConnectorPanel(Model.Store, this) },
            _ => IconPage(),
        })
        {
            column.Children.Add(element);
        }
        page.Content = AlignPageColumn(column);
        FitPageColumn();
        if (renderedTab is { } previous && previous != tab)
        {
            page.ChangeView(null, 0, null);
            Motion.Reveal(column, y: 6);
        }
        renderedTab = tab;
    }

    private void RenderSearchResults(string query)
    {
        var matches = SettingEntry.Matching(query);
        var column = Ui.Column(6, Ui.Title(L10n.Get("Settings_SearchResults")).Margin(0, 0, 0, 16));
        column.MaxWidth = 1000;
        if (matches.Count == 0)
        {
            column.Children.Add(Ui.Text(L10n.Format("Settings_NoResults", query), 14, null, Ui.TextSecondary));
        }
        else
        {
            foreach (var entry in matches)
            {
                var subtitle = entry.IsPane ? null : Ui.Caption(entry.Location, Ui.TextSecondary);
                var row = Ui.Columns("auto,*,auto",
                    Ui.Icon(SettingEntry.PaneGlyph(entry.Pane), 16, Ui.TextSecondary).Margin(0, 0, 14, 0),
                    Ui.Column(2, Ui.Text(entry.Title, 14, FontWeights.SemiBold), subtitle),
                    Ui.Icon(L10n.Chevron(), 12, Ui.TextTertiary));
                var button = new Button
                {
                    Content = row,
                    HorizontalAlignment = HorizontalAlignment.Stretch,
                    HorizontalContentAlignment = HorizontalAlignment.Stretch,
                    Padding = new Thickness(16, 12, 16, 12),
                    CornerRadius = new CornerRadius(4),
                    Background = Ui.CardBackground,
                    BorderBrush = Ui.CardStroke,
                    BorderThickness = new Thickness(1),
                }.Id($"settings-result-{entry.Id}", entry.Title);
                button.Click += (_, _) => Reveal(entry.Pane, entry.IsPane ? null : entry.Id);
                column.Children.Add(button);
            }
        }
        page.Content = AlignPageColumn(column);
        FitPageColumn();
        page.ChangeView(null, 0, null);
    }

    private static FrameworkElement AlignPageColumn(StackPanel column)
    {
        column.MaxWidth = 1000;
        column.HorizontalAlignment = HorizontalAlignment.Left;
        foreach (var child in column.Children.OfType<FrameworkElement>())
        {
            child.HorizontalAlignment = HorizontalAlignment.Stretch;
        }
        return column;
    }

    private void FitPageColumn()
    {
        if (page.Content is not FrameworkElement column) return;
        var available = page.ViewportWidth > 0 ? page.ViewportWidth : Math.Max(0, page.ActualWidth - page.Padding.Left - page.Padding.Right);
        if (available <= 0) return;
        column.Width = Math.Min(1000, available);
        column.HorizontalAlignment = HorizontalAlignment.Left;
    }


    private Border Card(SettingEntry entry, string? description, UIElement? control, string? glyph = null,
        bool enabled = true, bool stacked = false) =>
        Card(entry.Title, description, control, glyph, enabled, stacked, entry.Id);

    private Border Card(string title, string? description, UIElement? control, string? glyph = null,
        bool enabled = true, bool stacked = false, string? settingId = null)
    {
        var text = Ui.Column(4, Ui.Text(title, 14, FontWeights.SemiBold, wrap: true),
            description is null ? null : Ui.Text(description, 13, null, Ui.TextSecondary, wrap: true));
        text.VerticalAlignment = VerticalAlignment.Center;
        var icon = glyph is null ? null : Ui.Icon(glyph, 18, Ui.TextSecondary).Margin(0, 0, 16, 0);
        var grid = stacked ? Ui.Columns("auto,*", icon, Ui.Column(12, text, control)) : Ui.Columns("auto,*,auto", icon, text, control);
        if (control is FrameworkElement element)
        {
            element.VerticalAlignment = VerticalAlignment.Center;
            if (!stacked) element.Margin = new Thickness(16, 0, 0, 0);
        }
        var highlighted = settingId is not null && settingId == revealedSettingId;
        var card = new Border
        {
            Child = grid,
            MinHeight = 68,
            Padding = new Thickness(16, 12, 16, 12),
            CornerRadius = new CornerRadius(4),
            Background = highlighted ? Ui.Solid(Ui.AccentColor with { A = 0x18 }) : Ui.CardBackground,
            BorderBrush = highlighted ? Ui.Accent : Ui.CardStroke,
            BorderThickness = new Thickness(highlighted ? 1.5 : 1),
            Opacity = enabled ? 1 : 0.5,
            IsHitTestVisible = enabled,
        };
        if (settingId is not null) settingCards[settingId] = card;
        return card;
    }

    private static FrameworkElement Heading(string text) => Ui.Text(text, 14, FontWeights.SemiBold).Margin(0, 20, 0, 6);

    private static FrameworkElement Footnote(string text) => Ui.Text(text, 12, null, Ui.TextSecondary, wrap: true).Margin(2, 6, 0, 0);

    private ToggleSwitch Switch(string key, string id)
    {
        var toggle = new ToggleSwitch { IsOn = Settings.Bool(key), OnContent = L10n.Get("Common_On"), OffContent = L10n.Get("Common_Off"), MinWidth = 0 }.Id(id);
        toggle.Toggled += (_, _) => Settings.Set(key, toggle.IsOn);
        return toggle;
    }

    private ComboBox LanguageChoice()
    {
        var box = new ComboBox { MinWidth = 168, MaxWidth = 240 }.Id("setting-language");
        var current = Settings.String(SettingKey.AppLanguage);
        if (string.IsNullOrWhiteSpace(current)) current = L10n.SystemTag;
        foreach (var option in L10n.Supported)
        {
            var item = new ComboBoxItem { Content = L10n.OptionLabel(option), Tag = option.Tag };
            box.Items.Add(item);
            if (string.Equals(option.Tag, current, StringComparison.OrdinalIgnoreCase)) box.SelectedItem = item;
        }
        box.SelectionChanged += (_, _) =>
        {
            if (box.SelectedItem is ComboBoxItem { Tag: string tag }) Settings.Set(SettingKey.AppLanguage, tag);
        };
        return box;
    }

    private ComboBox Choice<T>(string key, T fallback, Func<T, string> title, string id) where T : struct, Enum
    {
        var box = new ComboBox { MinWidth = 152, MaxWidth = 224 }.Id(id);
        var current = Settings.Choice(key, fallback);
        foreach (var value in Enum.GetValues<T>())
        {
            var item = new ComboBoxItem { Content = title(value), Tag = value };
            box.Items.Add(item);
            if (EqualityComparer<T>.Default.Equals(value, current)) box.SelectedItem = item;
        }
        box.SelectionChanged += (_, _) =>
        {
            if (box.SelectedItem is ComboBoxItem { Tag: T value }) Settings.Set(key, value);
        };
        return box;
    }

    private FrameworkElement NumberSlider(string key, double min, double max, string id, bool enabled)
    {
        var slider = new Slider { Minimum = min, Maximum = max, StepFrequency = 1, Width = 180, Value = Settings.Double(key), IsEnabled = enabled }.Id(id);
        var value = Ui.Text(Pixels(slider.Value), 13, null, Ui.TextSecondary).Width(44);
        value.TextAlignment = TextAlignment.Right;
        slider.ValueChanged += (_, _) =>
        {
            value.Text = Pixels(slider.Value);
            Settings.Set(key, Math.Round(slider.Value));
        };
        return Ui.Row(8, slider, value);
    }

    private static string Pixels(double value) => L10n.Format("Settings_Pixels", Math.Round(value));


    private IEnumerable<FrameworkElement> General()
    {
        yield return Card(SettingEntry.AppLanguage, L10n.Get("Setting_Language_Desc"), LanguageChoice(), "\uE774");
        yield return Card(SettingEntry.LaunchPage, null, Choice(SettingKey.LaunchPage, LaunchPage.LastProject, value => value.Title(), "setting-launch-page"), "");
        yield return Card(SettingEntry.NewTaskPosition, null, Choice(SettingKey.NewTaskPosition, NewTaskPosition.Bottom, value => value.Title(), "setting-new-task-position"), "");
        yield return Card(SettingEntry.ConfirmDeletes, null, Switch(SettingKey.ConfirmDeletes, "setting-confirm-deletes"), "");
        yield return Card(SettingEntry.DismissDialogsOnOutsideClick, "Click the dimmed backdrop to dismiss dialogs and overlays.",
            Switch(SettingKey.DismissDialogsOnOutsideClick, "setting-dismiss-dialogs-outside"), "\uE8BB");
        yield return Heading(SettingEntry.AgentsSection);
        var path = new ToggleSwitch { IsOn = CommandPath.IsInstalled(), OnContent = L10n.Get("Common_On"), OffContent = L10n.Get("Common_Off"), MinWidth = 0 }.Id("setting-command-path");
        path.Toggled += (_, _) =>
        {
            var done = path.IsOn ? CommandPath.Install() : CommandPath.Uninstall();
            if (!done) shell.ShowError(L10n.Get("Common_PathUpdateFailed"));
            path.IsOn = CommandPath.IsInstalled();
        };
        yield return Card(SettingEntry.CommandPath,
            L10n.Format("Setting_CommandPath_Desc", L10n.Ltr(CommandPath.Folder)),
            path, "");
        var copyWin = CopyMcpButton("Windows", () => McpCommand.Windows(CommandPath.Executable), "setting-copy-mcp-windows");
        var copyWsl = CopyMcpButton("WSL", () => McpCommand.Wsl(CommandPath.Executable), "setting-copy-mcp-wsl");
        yield return Card(SettingEntry.CopyMcpCommand,
            L10n.Get("Setting_CopyMcpCommand_Desc"),
            Ui.Row(8, copyWin, copyWsl), "");
    }

    private static Button CopyMcpButton(string label, Func<string> build, string id)
    {
        Button button = null!;
        button = Ui.Button(label, async () =>
        {
            var package = new DataPackage();
            package.SetText(build());
            Clipboard.SetContent(package);
            button.Content = Ui.Row(8, Ui.Icon("", 14), Ui.Text(L10n.Get("Common_Copied"), 14));
            await Task.Delay(1500);
            button.Content = Ui.Row(8, Ui.Icon("", 14), Ui.Text(label, 14));
        }, glyph: "").Id(id);
        return button;
    }

    private IEnumerable<FrameworkElement> Appearance()
    {
        yield return Card(SettingEntry.Appearance, L10n.Get("Setting_Appearance_Desc"), Choice(SettingKey.Appearance, AppAppearance.System, value => value.Title(), "setting-appearance"), "");
        var accents = new FlowPanel { Spacing = 6 };
        var current = Settings.Choice(SettingKey.Accent, AccentChoice.System);
        foreach (var choice in Enum.GetValues<AccentChoice>())
        {
            var color = choice.Hex() is { } hex ? Ui.Hex(hex) : Accent.SystemColor;
            var dot = new Border
            {
                Width = 24,
                Height = 24,
                CornerRadius = new CornerRadius(12),
                Background = Ui.Solid(color),
                BorderBrush = choice == current ? Ui.TextPrimary : (choice == AccentChoice.System ? Ui.Solid(Microsoft.UI.Colors.White) : Ui.Transparent),
                BorderThickness = new Thickness(choice == current ? 2.5 : 1),
            };
            var button = new Button { Content = dot, Padding = new Thickness(4), MinWidth = 32, Background = Ui.Transparent, BorderThickness = new Thickness(0) }
                .Tip(choice.Title()).Id($"setting-accent-{choice.ToString().ToLowerInvariant()}");
            button.Click += (_, _) =>
            {
                Settings.Set(SettingKey.Accent, choice);
                Render();
            };
            accents.Children.Add(button);
        }
        yield return Card(SettingEntry.Accent, L10n.Get("Setting_Accent_Desc"), accents, "", stacked: true);
        var densityNote = Model.SpaceProject is { } densityProject
            ? L10n.Format("Setting_Density_DescProject", densityProject.Name)
            : L10n.Get("Setting_Density_DescDefault");
        yield return Card(SettingEntry.Density, densityNote, Choice(SettingKey.Density, CardDensity.Comfortable, value => value.Title(), "setting-density"), "");
        yield return Card(SettingEntry.TintedOverlays, L10n.Get("Setting_TintedOverlays_Desc"), Switch(SettingKey.TintedOverlays, "setting-tinted-overlays"), "");
        yield return Heading(SettingEntry.PageFrameSection);
        var frame = Settings.Bool(SettingKey.PageFrame);
        var toggle = Switch(SettingKey.PageFrame, "setting-page-frame");
        toggle.Toggled += (_, _) => Render();
        yield return Card(SettingEntry.PageFrame, L10n.Get("Setting_PageFrame_Desc"), toggle, "");
        yield return Card(SettingEntry.PageFrameWidth, null, NumberSlider(SettingKey.PageFrameWidth, PageFrame.MinWidth, PageFrame.MaxWidth, "setting-frame-width", frame), enabled: frame);
        yield return Card(SettingEntry.PageCornerRadius, null, NumberSlider(SettingKey.PageCornerRadius, PageFrame.MinCorner, PageFrame.MaxCorner, "setting-page-corners", frame), enabled: frame);
        yield return Card(SettingEntry.PageFrameInFullScreen, null, Choice(SettingKey.PageFrameInFullScreen, FullScreenFrame.Keep, value => value.Title(), "setting-frame-full-screen"), enabled: frame);
    }

    private IEnumerable<FrameworkElement> SidebarPage()
    {
        yield return Card(SettingEntry.SidebarAutoHides, null, Switch(SettingKey.SidebarAutoHides, "setting-sidebar-auto-hides"), "");
        yield return Card(SettingEntry.ThemeTint, L10n.Get("Setting_ThemeTint_Desc"), Choice(SettingKey.ThemeTint, ThemeTint.Window, value => value.Title(), "setting-theme-tint"), "");
        yield return Card(SettingEntry.SwipeBetweenProjects, L10n.Get("Setting_SwipeBetweenProjects_Desc"), Switch(SettingKey.SwipeBetweenProjects, "setting-swipe"), "");
        yield return Card(SettingEntry.SidebarShowsPlanning, null, Switch(SettingKey.SidebarShowsPlanning, "setting-sidebar-planning"), "");
        yield return Footnote(L10n.Get("Setting_SidebarFootnote"));
    }

    private IEnumerable<FrameworkElement> Board()
    {
        if (Model.SpaceProject is { } boardProject)
            yield return Footnote(L10n.Format("Setting_BoardScopeFootnote", boardProject.Name));
        yield return Card(SettingEntry.CardStyle, L10n.Get("Setting_CardStyle_Desc"), Choice(SettingKey.CardStyle, CardStyle.Glass, value => value.Title(), "setting-card-style"), "");
        yield return Heading(SettingEntry.ShowOnCardsSection);
        yield return Card(SettingEntry.ShowTaskId, null, Switch(SettingKey.ShowTaskId, "setting-show-id"));
        yield return Card(SettingEntry.ShowPriority, null, Switch(SettingKey.ShowPriority, "setting-show-priority"));
        yield return Card(SettingEntry.ShowLabels, null, Switch(SettingKey.ShowLabels, "setting-show-labels"));
        yield return Card(SettingEntry.ShowDueDate, null, Switch(SettingKey.ShowDueDate, "setting-show-due"));
        yield return Card(SettingEntry.ShowModule, null, Switch(SettingKey.ShowModule, "setting-show-module"));
        yield return Heading(SettingEntry.LanesSection);
        yield return Card(SettingEntry.ShowBacklogColumn, null, Switch(SettingKey.ShowBacklogColumn, "setting-show-backlog"));
        yield return Card(SettingEntry.DoneDisplay, L10n.Get("Setting_DoneDisplay_Desc"),
            Choice(SettingKey.DoneDisplay, DoneDisplay.Expanded, value => value.Title(), "setting-done-display"));
        yield return Card(SettingEntry.DoneWindow, L10n.Get("Setting_DoneWindow_Desc"),
            Choice(SettingKey.DoneWindow, DoneWindow.Month, value => value.Title(), "setting-done-window"));
    }

    private IEnumerable<FrameworkElement> Data()
    {
        var reveal = Ui.Button(L10n.Get("Setting_ShowInExplorer"), () => Explorer.Select(Model.StorePath)).Id("setting-show-data");
        yield return Card(SettingEntry.DataFile, L10n.Ltr(Model.StorePath), reveal, "");
        yield return Heading(SettingEntry.BackupsSection);
        yield return Card(SettingEntry.AutomaticBackups, L10n.Format("Setting_AutomaticBackups_Desc", L10n.Number(Backups.Kept)),
            Switch(SettingKey.AutomaticBackups, "setting-backups"), "");
        var attachments = Card(SettingEntry.BackUpAttachments, L10n.Get("Setting_BackUpAttachments_Desc"),
            Switch(SettingKey.BackUpAttachments, "setting-backup-attachments"));
        ToolTipService.SetToolTip(attachments, L10n.Get("Setting_BackUpAttachments_Tip"));
        yield return attachments;
        var last = Backups.LastBackup(Settings) is { } when ? when.ToString("g", L10n.FormatCulture) : L10n.Get("Setting_Never");
        var show = Ui.Button(L10n.Get("Setting_ShowBackups"), () =>
        {
            var folder = Backups.Folder(Model.StorePath);
            Directory.CreateDirectory(folder);
            Explorer.Open(folder);
        }).Id("setting-show-backups");
        // The new time of the last backup draws the page again (OnSettingChanged).
        var now = Ui.Button(L10n.Get("Setting_BackUpNow"), () => _ = Backups.BackUpAsync(Model.StorePath, Settings,
            message => shell.DispatcherQueue.TryEnqueue(() => Model.ErrorMessage = message)), accent: true).Id("setting-back-up-now");
        yield return Card(SettingEntry.LastBackup, last, Ui.Row(8, show, now));
        yield return Heading(SettingEntry.MoveDataSection);
        var import = Ui.Button(L10n.Get("Cmd_Import"), () => _ = DataTransfer.Import(shell, this)).Id("setting-import");
        var export = Ui.Button(L10n.Get("Cmd_Export"), () => _ = DataTransfer.Export(shell, this)).Id("setting-export");
        yield return Card(SettingEntry.Transfer, L10n.Get("Setting_Transfer_Desc"), Ui.Row(8, import, export), "");
    }

    private IEnumerable<FrameworkElement> IconPage()
    {
        var look = Settings.Choice(SettingKey.AppIconLook, AppIconLook.Light);
        var lookBox = Choice(SettingKey.AppIconLook, AppIconLook.Light, value => value.Title(), "setting-icon-look");
        lookBox.SelectionChanged += (_, _) => DispatcherQueue.TryEnqueue(Render);
        yield return Card(SettingEntry.AppIconLook, L10n.Get("Setting_AppIconLook_Desc"), lookBox, "");
        var chosen = Settings.Choice(SettingKey.AppIcon, AppIconStyle.Columns);
        var grid = new VariableSizedWrapGrid { Orientation = Orientation.Horizontal, ItemWidth = 104, ItemHeight = 108 };
        foreach (var style in Enum.GetValues<AppIconStyle>())
        {
            var tile = new Border
            {
                Child = new Image { Source = AppIcon.Bitmap(style, look, 128), Width = 56, Height = 56 },
                Padding = new Thickness(6),
                CornerRadius = new CornerRadius(12),
                BorderBrush = style == chosen ? Ui.Accent : Ui.Transparent,
                BorderThickness = new Thickness(2.5),
                HorizontalAlignment = HorizontalAlignment.Center,
            };
            var label = Ui.Text(style.Title(), 12, null, style == chosen ? Ui.TextPrimary : Ui.TextSecondary);
            label.HorizontalAlignment = HorizontalAlignment.Center;
            var button = new Button
            {
                Content = Ui.Column(6, tile, label),
                Background = Ui.Transparent,
                BorderThickness = new Thickness(0),
                Padding = new Thickness(4),
            }.Id($"setting-icon-{AppSettings.RawValue(style)}", style.Title());
            button.Click += (_, _) =>
            {
                Settings.Set(SettingKey.AppIcon, style);
                Render();
            };
            grid.Children.Add(button);
        }
        yield return Heading(SettingEntry.AppIconSection);
        var iconCard = Ui.Card(grid, 16, 4);
        if (revealedSettingId == SettingEntry.AppIcon.Id)
        {
            iconCard.Background = Ui.Solid(Ui.AccentColor with { A = 0x18 });
            iconCard.BorderBrush = Ui.Accent;
            iconCard.BorderThickness = new Thickness(1.5);
        }
        settingCards[SettingEntry.AppIcon.Id] = iconCard;
        yield return iconCard;
        yield return Footnote(L10n.Get("Setting_AppIconFootnote"));
    }
}

internal static partial class WindowSizing
{
    // Match the Mac Settings window: 880×700 default, resizable.
    private const int DefaultWidth = 880;
    private const int DefaultHeight = 700;
    private const int GwlpHwndParent = -8;

    public static bool AttachOwner(Window window, Window owner)
    {
        var child = WinRT.Interop.WindowNative.GetWindowHandle(window);
        var parent = WinRT.Interop.WindowNative.GetWindowHandle(owner);
        if (child == nint.Zero || parent == nint.Zero) return false;
        SetLastError(0);
        var previous = SetWindowLongPtr(child, GwlpHwndParent, parent);
        return OwnedWindowPolicy.IsOwnershipAttached(previous, Marshal.GetLastPInvokeError());
    }

    public static void PlaceSettings(Window window, Window owner)
    {
        var source = owner.AppWindow;
        var target = window.AppWindow;
        var display = DisplayArea.GetFromWindowId(source.Id, DisplayAreaFallback.Nearest).WorkArea;
        var scale = owner.Content is FrameworkElement { XamlRoot: { } root } ? root.RasterizationScale
            : window.Content is FrameworkElement { XamlRoot: { } own } ? own.RasterizationScale
            : 1;
        var width = Math.Min(display.Width, Math.Max(1, (int)Math.Round(DefaultWidth * scale)));
        var height = Math.Min(display.Height, Math.Max(1, (int)Math.Round(DefaultHeight * scale)));

        if (target.Presenter is OverlappedPresenter presenter)
        {
            if (presenter.State != OverlappedPresenterState.Restored) presenter.Restore();
            presenter.IsResizable = true;
            presenter.IsMaximizable = true;
            presenter.IsMinimizable = false;
        }

        var x = display.X + Math.Max(0, (display.Width - width) / 2);
        var y = display.Y + Math.Max(0, (display.Height - height) / 2);
        target.MoveAndResize(new RectInt32(x, y, width, height));
    }

    [LibraryImport("kernel32.dll")]
    private static partial void SetLastError(uint dwErrCode);

    [LibraryImport("user32.dll", EntryPoint = "SetWindowLongPtrW", SetLastError = true)]
    private static partial nint SetWindowLongPtr(nint hwnd, int index, nint newLong);
}

public static class Explorer
{
    public static void Open(string folder) =>
        System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("explorer.exe") { ArgumentList = { folder }, UseShellExecute = false });

    public static void Select(string file) =>
        System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("explorer.exe") { Arguments = $"/select,\"{file}\"", UseShellExecute = false });
}

public static partial class CommandPath
{
    public static string Folder => Path.Combine(AppContext.BaseDirectory, "bin");
    public static string Executable => Path.Combine(Folder, "openboard.exe");

    private static List<string> Entries()
    {
        using var key = Registry.CurrentUser.OpenSubKey("Environment");
        var value = key?.GetValue("Path", "", RegistryValueOptions.DoNotExpandEnvironmentNames) as string ?? "";
        return value.Split(';', StringSplitOptions.RemoveEmptyEntries).ToList();
    }

    private static bool Same(string entry) =>
        string.Equals(Environment.ExpandEnvironmentVariables(entry).TrimEnd('\\'), Folder, StringComparison.OrdinalIgnoreCase);

    public static bool IsInstalled() => Entries().Any(Same);

    public static bool Install() => File.Exists(Path.Combine(Folder, "openboard.exe")) &&
        (IsInstalled() || Write(Entries().Append(Folder)));

    public static bool Uninstall() => Write(Entries().Where(entry => !Same(entry)));

    private static bool Write(IEnumerable<string> entries)
    {
        try
        {
            using var key = Registry.CurrentUser.CreateSubKey("Environment");
            key.SetValue("Path", string.Join(';', entries), RegistryValueKind.ExpandString);
            SendMessageTimeout(0xFFFF, 0x001A, 0, "Environment", 2, 1000, out _);
            return true;
        }
        catch (Exception error) when (error is UnauthorizedAccessException or System.Security.SecurityException or IOException)
        {
            return false;
        }
    }

    [LibraryImport("user32.dll", EntryPoint = "SendMessageTimeoutW", StringMarshalling = StringMarshalling.Utf16)]
    private static partial nint SendMessageTimeout(nint window, uint message, nint wParam, string lParam, uint flags, uint timeout, out nint result);
}
