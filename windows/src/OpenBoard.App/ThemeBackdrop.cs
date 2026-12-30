using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using OpenBoard.Core;
using Windows.Foundation;
using Windows.System.Power;
using Windows.UI.ViewManagement;

namespace OpenBoard.App;

public sealed class ThemeBackdrop
{
    private static readonly AccessibilitySettings Accessibility = new();
    private static readonly string[] WelcomeColors = { "#5B6AF0", "#8B6CE8", "#4BA8E6" };

    private readonly MainWindow shell;
    private readonly Grid root = new() { IsHitTestVisible = false };
    private readonly Microsoft.UI.Xaml.Shapes.Rectangle baseLayer = new();
    private readonly Microsoft.UI.Xaml.Shapes.Rectangle gradient = new();
    private readonly Canvas grain = new() { IsHitTestVisible = false };
    private readonly SolidColorBrush wash = new();
    private readonly LinearGradientBrush colors = new() { StartPoint = new(0, 0), EndPoint = new(1, 1) };
    private static WriteableBitmap? noise;
    private Size grainSize;
    private Size lastRootSize;
    private string? lastRenderKey;

    public FrameworkElement Element => root;

    public (Project? Other, double Progress) Blend { get; set; }

    public ThemeBackdrop(MainWindow shell)
    {
        this.shell = shell;
        baseLayer.Fill = wash;
        gradient.Fill = colors;
        root.Children.Add(baseLayer);
        root.Children.Add(gradient);
        root.Children.Add(grain);
        root.SizeChanged += (_, e) =>
        {
            lastRootSize = e.NewSize;
            if (grain.Visibility == Visibility.Visible) LayoutGrain(e.NewSize);
        };
    }

    internal static bool SupportsDefaultGrain()
    {
        if (!Motion.Enabled || Accessibility.HighContrast) return false;
        try
        {
            if (PowerManager.EnergySaverStatus == EnergySaverStatus.On) return false;
        }
        catch (Exception)
        {
        }
        if (Environment.ProcessorCount < 4) return false;
        var memoryBytes = GC.GetGCMemoryInfo().TotalAvailableMemoryBytes;
        if (memoryBytes > 0 && memoryBytes < 6L * 1024 * 1024 * 1024) return false;
        return true;
    }

    public SpaceTheme CurrentTheme()
    {
        var model = shell.Model;
        if (model.IsShowingWelcome)
        {
            return SpaceTheme.Make(WelcomeColors, ThemeMode.Auto, 0.36,
                SupportsDefaultGrain() ? Onboarding.DefaultProjectGrain / 100.0 : 0);
        }
        var id = model.Pager.CurrentId(model);
        var theme = SpaceTheme.Of(id is null ? null : model.ProjectWithId(id));
        if (Blend.Other is { } other) theme = theme.MixedWith(SpaceTheme.Of(other), Blend.Progress);
        return theme;
    }

    public void Render()
    {
        var tint = shell.Settings.Choice(SettingKey.ThemeTint, ThemeTint.Window);
        var showingWelcome = shell.Model.IsShowingWelcome;
        if (Accessibility.HighContrast || tint == ThemeTint.Off ||
            (!showingWelcome && shell.Model.Projects.Count == 0 && shell.Model.ProjectDraft is null))
        {
            if (lastRenderKey == "off") return;
            lastRenderKey = "off";
            root.Visibility = Visibility.Collapsed;
            grain.Visibility = Visibility.Collapsed;
            return;
        }
        var theme = CurrentTheme();
        var dark = theme.Mode switch { ThemeMode.Dark => true, ThemeMode.Light => false, _ => Ui.IsDark };
        var width = !showingWelcome && tint == ThemeTint.Sidebar ? shell.SidebarVisibleWidth : -1;
        var grainVisible = theme.Grain > 0;
        var renderKey = $"{showingWelcome}|{tint}|{dark}|{width:F1}|{grainVisible}|{theme.Base}|{theme.BaseOpacity:F3}|{theme.Intensity:F3}|{theme.Grain:F3}|{string.Join(',', theme.Stops)}";
        if (renderKey == lastRenderKey) return;
        lastRenderKey = renderKey;
        root.Visibility = Visibility.Visible;
        root.Width = !showingWelcome && tint == ThemeTint.Sidebar ? shell.SidebarVisibleWidth : double.NaN;
        root.HorizontalAlignment = !showingWelcome && tint == ThemeTint.Sidebar ? HorizontalAlignment.Left : HorizontalAlignment.Stretch;
        var washOpacity = showingWelcome
            ? (dark ? 0.14 : 0.10)
            : theme.BaseOpacity * (tint == ThemeTint.Sidebar ? 1 : 0.85);
        wash.Color = Ui.Hex(theme.Base, washOpacity);
        while (colors.GradientStops.Count > theme.Stops.Length)
            colors.GradientStops.RemoveAt(colors.GradientStops.Count - 1);
        for (var index = 0; index < theme.Stops.Length; index++)
        {
            if (index == colors.GradientStops.Count) colors.GradientStops.Add(new GradientStop());
            var stop = colors.GradientStops[index];
            stop.Color = Ui.Hex(theme.Stops[index]);
            stop.Offset = index / (double)Math.Max(1, theme.Stops.Length - 1);
        }
        gradient.Opacity = showingWelcome
            ? (dark ? 0.24 : 0.16)
            : theme.Strength(isWash: false, isDark: dark) * 0.75;
        grain.Opacity = grainVisible ? theme.Grain * (dark ? 0.22 : 0.3) : 0;
        grain.Visibility = grainVisible ? Visibility.Visible : Visibility.Collapsed;
        if (grainVisible && lastRootSize.Width > 0 && lastRootSize.Height > 0) LayoutGrain(lastRootSize);
    }

    public bool SidebarIsDark()
    {
        var tint = shell.Settings.Choice(SettingKey.ThemeTint, ThemeTint.Window);
        if (Accessibility.HighContrast || tint == ThemeTint.Off ||
            (!shell.Model.IsShowingWelcome && shell.Model.Projects.Count == 0 && shell.Model.ProjectDraft is null)) return Ui.IsDark;
        return CurrentTheme().Mode switch { ThemeMode.Dark => true, ThemeMode.Light => false, _ => Ui.IsDark };
    }

    public bool TitleBarIsDark()
    {
        var tint = shell.Settings.Choice(SettingKey.ThemeTint, ThemeTint.Window);
        if (Accessibility.HighContrast || tint != ThemeTint.Window ||
            (!shell.Model.IsShowingWelcome && shell.Model.Projects.Count == 0 && shell.Model.ProjectDraft is null)) return Ui.IsDark;
        return CurrentTheme().Mode switch { ThemeMode.Dark => true, ThemeMode.Light => false, _ => Ui.IsDark };
    }

    private void LayoutGrain(Size size)
    {
        var columns = (int)Math.Ceiling(size.Width / 256);
        var rows = (int)Math.Ceiling(size.Height / 256);
        if (grainSize.Width == columns && grainSize.Height == rows) return;
        grainSize = new Size(columns, rows);
        grain.Children.Clear();
        noise ??= MakeNoise();
        for (var row = 0; row < rows; row++)
        {
            for (var column = 0; column < columns; column++)
            {
                var image = new Image { Source = noise, Width = 256, Height = 256, Stretch = Stretch.None };
                Canvas.SetLeft(image, column * 256);
                Canvas.SetTop(image, row * 256);
                grain.Children.Add(image);
            }
        }
    }

    private static WriteableBitmap MakeNoise()
    {
        const int side = 256;
        var bitmap = new WriteableBitmap(side, side);
        var pixels = new byte[side * side * 4];
        var random = new Random(7);
        for (var index = 0; index < side * side; index++)
        {
            var value = (byte)random.Next(0, 256);
            var alpha = (byte)random.Next(0, 90);
            var premultiplied = (byte)(value * alpha / 255);
            pixels[index * 4] = premultiplied;
            pixels[index * 4 + 1] = premultiplied;
            pixels[index * 4 + 2] = premultiplied;
            pixels[index * 4 + 3] = alpha;
        }
        using (var stream = System.Runtime.InteropServices.WindowsRuntime.WindowsRuntimeBufferExtensions.AsStream(bitmap.PixelBuffer))
        {
            stream.Write(pixels, 0, pixels.Length);
        }
        bitmap.Invalidate();
        return bitmap;
    }
}
