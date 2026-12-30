using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using OpenBoard.Core;
using Windows.System;

namespace OpenBoard.App;

public sealed class WelcomeView
{
    private static readonly FontFamily DisplayFont = new("Segoe UI Variable Display, Segoe UI");

    private readonly MainWindow shell;
    private readonly ScrollViewer scroll = new()
    {
        HorizontalScrollMode = ScrollMode.Disabled,
        HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
        VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
    };
    private readonly Grid host = new();
    private readonly StackPanel content = new()
    {
        Spacing = 0,
        MaxWidth = 580,
        HorizontalAlignment = HorizontalAlignment.Center,
        VerticalAlignment = VerticalAlignment.Center,
    };
    private readonly Image appMark = new()
    {
        Width = 52,
        Height = 52,
        HorizontalAlignment = HorizontalAlignment.Center,
        Margin = new Thickness(0, 0, 0, 22),
    };
    private readonly TextBlock heading = new()
    {
        Text = "Make room for your work.",
        FontFamily = DisplayFont,
        FontSize = 38,
        FontWeight = FontWeights.SemiBold,
        TextAlignment = TextAlignment.Center,
        TextWrapping = TextWrapping.Wrap,
        Margin = new Thickness(0, 0, 0, 10),
    };
    private readonly TextBlock subtitle = new()
    {
        Text = "Organize projects and tasks. Everything stays on this device.",
        FontSize = 15.5,
        LineHeight = 23,
        TextAlignment = TextAlignment.Center,
        TextWrapping = TextWrapping.Wrap,
        Margin = new Thickness(0, 0, 0, 30),
    };
    private readonly StackPanel actions = new()
    {
        Spacing = 10,
        MaxWidth = 280,
        HorizontalAlignment = HorizontalAlignment.Stretch,
    };
    private Button? createButton;
    private Button? importButton;
    private Button? skipButton;
    private bool revealed;
    private bool playedIntro;
    private bool? renderedDark;
    private Windows.UI.Color? renderedAccent;
    private (AppIconStyle Style, AppIconLook Look)? renderedIcon;

    public FrameworkElement Element => scroll;
    private AppModel Model => shell.Model;
    private AppSettings Settings => shell.Settings;

    public WelcomeView(MainWindow shell)
    {
        this.shell = shell;
        heading.Id("welcome-heading");
        content.Children.Add(appMark);
        content.Children.Add(heading);
        content.Children.Add(subtitle);
        content.Children.Add(actions);

        host.Children.Add(content);
        host.KeyDown += (_, e) =>
        {
            if (e.Key != VirtualKey.Escape || !Model.IsShowingWelcome || Model.OpenPresentation is not null) return;
            e.Handled = true;
            Model.SkipWelcome();
        };

        scroll.Content = host;
        scroll.Loaded += (_, _) =>
        {
            if (Model.IsShowingWelcome && !revealed) PlayEntrance();
        };
        scroll.SizeChanged += (_, e) =>
        {
            host.MinWidth = e.NewSize.Width;
            host.MinHeight = e.NewSize.Height;
            UpdateLayoutMetrics(e.NewSize.Width, e.NewSize.Height);
        };
        scroll.Id("welcome-view", "Welcome to OpenBoard");
    }

    public void Reset()
    {
        revealed = false;
    }

    public void Render()
    {
        var dark = Ui.IsDark;
        var accent = Ui.AccentColor;
        var iconKey = (Settings.Choice(SettingKey.AppIcon, AppIconStyle.Columns),
            Settings.Choice(SettingKey.AppIconLook, AppIconLook.Light));
        if (renderedIcon != iconKey)
        {
            renderedIcon = iconKey;
            appMark.Source = AppIcon.Source(Settings, 128);
        }
        heading.Foreground = Ui.TextPrimary;
        subtitle.Foreground = Ui.TextSecondary;

        if (createButton is null || renderedDark != dark || renderedAccent != accent)
        {
            renderedDark = dark;
            renderedAccent = accent;
            RebuildActions();
        }

        if (!revealed && scroll.IsLoaded) PlayEntrance();
    }

    private void PlayEntrance()
    {
        revealed = true;
        if (!playedIntro)
        {
            playedIntro = true;
            Motion.RevealStaggered(shell.Backdrop.Element, y: 0f, delayMilliseconds: 0, durationMilliseconds: 480);
            Motion.RevealStaggered(appMark, y: 12f, delayMilliseconds: 120, durationMilliseconds: 440, initialScale: 0.84f);
            Motion.RevealStaggered(heading, y: 18f, delayMilliseconds: 440, durationMilliseconds: 460);
            Motion.RevealStaggered(subtitle, y: 12f, delayMilliseconds: 640, durationMilliseconds: 420);
            Motion.RevealStaggered(actions, y: 14f, delayMilliseconds: 820, durationMilliseconds: 440);
        }
        else
        {
            Motion.Reveal(content, y: 6, milliseconds: 160);
        }
        scroll.DispatcherQueue.TryEnqueue(() =>
        {
            if (Model.IsShowingWelcome && createButton is { IsLoaded: true })
                createButton.Focus(FocusState.Programmatic);
        });
    }

    private void RebuildActions()
    {
        actions.Children.Clear();
        createButton = Ui.Button("Create a project", Model.StartProjectFromWelcome, accent: true, glyph: "")
            .Id("welcome-create", "Create a project");
        createButton.HorizontalAlignment = HorizontalAlignment.Stretch;
        createButton.MinHeight = 42;
        createButton.Padding = new Thickness(16, 10, 16, 10);
        createButton.CornerRadius = new CornerRadius(6);

        importButton = Ui.Button("Import existing data", () => _ = DataTransfer.Import(shell), glyph: "")
            .Id("welcome-import", "Import existing data");
        importButton.HorizontalAlignment = HorizontalAlignment.Stretch;
        importButton.MinHeight = 42;
        importButton.Padding = new Thickness(16, 10, 16, 10);
        importButton.CornerRadius = new CornerRadius(6);

        skipButton = new Button
        {
            Content = Ui.Text("Skip", 13.5, FontWeights.Medium, Ui.TextSecondary),
            Background = Ui.Transparent,
            BorderBrush = Ui.Transparent,
            HorizontalAlignment = HorizontalAlignment.Center,
            Padding = new Thickness(14, 8, 14, 8),
            Margin = new Thickness(0, 4, 0, 0),
        }.Id("welcome-skip", "Skip");
        skipButton.Click += (_, _) => Model.SkipWelcome();

        actions.Children.Add(createButton);
        actions.Children.Add(importButton);
        actions.Children.Add(skipButton);
    }

    private void UpdateLayoutMetrics(double width, double height)
    {
        var narrow = width > 0 && width < 560;
        var horizontal = narrow ? 20 : 40;
        var bottomBias = height > 520 ? 36 : 16;
        content.Padding = new Thickness(horizontal, 24, horizontal, 24 + bottomBias);
        heading.FontSize = narrow ? 30 : 38;
        actions.Width = width > 0 ? Math.Min(280, Math.Max(200, width - horizontal * 2)) : 280;
    }
}
