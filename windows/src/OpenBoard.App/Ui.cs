using System.Globalization;
using Microsoft.UI;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;
using OpenBoard.Core;
using Windows.UI;

namespace OpenBoard.App;

public static class Ui
{
    public static bool IsDark { get; set; }
    private static readonly Windows.UI.ViewManagement.AccessibilitySettings Accessibility = new();
    public static string? OverlayTint { get; set; }
    public static bool UsesTintedOverlays => OverlayTint is not null && !Accessibility.HighContrast;

    private static readonly SolidColorBrush textPrimaryDark = new(Argb(0xFF, 0xFF, 0xFF, 0xFF));
    private static readonly SolidColorBrush textPrimaryLight = new(Argb(0xE4, 0, 0, 0));
    private static readonly SolidColorBrush textSecondaryDark = new(Argb(0xC5, 0xFF, 0xFF, 0xFF));
    private static readonly SolidColorBrush textSecondaryLight = new(Argb(0x9E, 0, 0, 0));
    private static readonly SolidColorBrush textTertiaryDark = new(Argb(0x87, 0xFF, 0xFF, 0xFF));
    private static readonly SolidColorBrush textTertiaryLight = new(Argb(0x72, 0, 0, 0));
    private static readonly SolidColorBrush cardBgDark = new(Argb(0x14, 0xFF, 0xFF, 0xFF));
    private static readonly SolidColorBrush cardBgLight = new(Argb(0xFF, 0xFF, 0xFF, 0xFF));
    private static readonly SolidColorBrush cardBgSecDark = new(Argb(0x0C, 0xFF, 0xFF, 0xFF));
    private static readonly SolidColorBrush cardBgSecLight = new(Argb(0xE6, 0xF6, 0xF6, 0xF6));
    private static readonly SolidColorBrush cardStrokeDark = new(Argb(0x1A, 0xFF, 0xFF, 0xFF));
    private static readonly SolidColorBrush cardStrokeLight = new(Argb(0x1A, 0, 0, 0));
    private static readonly SolidColorBrush surfaceStrokeBrush = new(Argb(0x66, 0x75, 0x75, 0x75));
    private static readonly SolidColorBrush dividerDark = new(Argb(0x18, 0xFF, 0xFF, 0xFF));
    private static readonly SolidColorBrush dividerLight = new(Argb(0x12, 0, 0, 0));
    private static readonly SolidColorBrush subtleSecDark = new(Argb(0x11, 0xFF, 0xFF, 0xFF));
    private static readonly SolidColorBrush subtleSecLight = new(Argb(0x0B, 0, 0, 0));
    private static readonly SolidColorBrush subtleTerDark = new(Argb(0x0B, 0xFF, 0xFF, 0xFF));
    private static readonly SolidColorBrush subtleTerLight = new(Argb(0x07, 0, 0, 0));
    private static readonly SolidColorBrush controlStrongDark = new(Argb(0x8B, 0xFF, 0xFF, 0xFF));
    private static readonly SolidColorBrush controlStrongLight = new(Argb(0x72, 0, 0, 0));
    private static readonly SolidColorBrush layerDark = new(Argb(0xEB, 0x1E, 0x1E, 0x22));
    private static readonly SolidColorBrush layerLight = new(Argb(0xF2, 0xF9, 0xF9, 0xFB));
    private static readonly SolidColorBrush layerAltDark = new(Argb(0xF0, 0x24, 0x24, 0x28));
    private static readonly SolidColorBrush layerAltLight = new(Argb(0xF6, 0xFF, 0xFF, 0xFF));
    private static readonly SolidColorBrush solidBaseDark = new(Argb(0xFF, 0x20, 0x20, 0x20));
    private static readonly SolidColorBrush solidBaseLight = new(Argb(0xFF, 0xF3, 0xF3, 0xF3));
    private static readonly SolidColorBrush solidLayerDark = new(Argb(0xFF, 0x2C, 0x2C, 0x2C));
    private static readonly SolidColorBrush solidLayerLight = new(Argb(0xFF, 0xFB, 0xFB, 0xFB));
    private static readonly SolidColorBrush smokeBrush = new(Argb(0x4D, 0, 0, 0));
    private static readonly SolidColorBrush transparentBrush = new(Colors.Transparent);
    private static readonly SolidColorBrush criticalDark = new(Argb(0xFF, 0xFF, 0x99, 0xA4));
    private static readonly SolidColorBrush criticalLight = new(Argb(0xFF, 0xC4, 0x2B, 0x1C));
    private static readonly SolidColorBrush successDark = new(Argb(0xFF, 0x6C, 0xCB, 0x5F));
    private static readonly SolidColorBrush successLight = new(Argb(0xFF, 0x0F, 0x7B, 0x0F));
    private static readonly SolidColorBrush cautionDark = new(Argb(0xFF, 0xFC, 0xE1, 0x00));
    private static readonly SolidColorBrush cautionLight = new(Argb(0xFF, 0x9D, 0x5D, 0x00));
    private static Color accentColor = Argb(0xFF, 0x00, 0x78, 0xD4);
    private static SolidColorBrush accentBrush = new(accentColor);
    private static SolidColorBrush accentTextDark = new(Lighten(accentColor, 0.45));
    private static SolidColorBrush accentTextLight = new(Darken(accentColor, 0.2));
    private static Color onAccentColor = ContrastInk(accentColor);
    private static SolidColorBrush onAccentBrush = new(onAccentColor);

    public static Color TextPrimaryColor => IsDark ? Argb(0xFF, 0xFF, 0xFF, 0xFF) : Argb(0xE4, 0, 0, 0);
    public static Brush TextPrimary => IsDark ? textPrimaryDark : textPrimaryLight;
    public static Brush TextSecondary => IsDark ? textSecondaryDark : textSecondaryLight;
    public static Brush TextTertiary => IsDark ? textTertiaryDark : textTertiaryLight;
    public static Brush CardBackground => IsDark ? cardBgDark : cardBgLight;
    public static Brush CardBackgroundSecondary => IsDark ? cardBgSecDark : cardBgSecLight;
    public static Brush CardStroke => IsDark ? cardStrokeDark : cardStrokeLight;
    public static Brush SurfaceStroke => surfaceStrokeBrush;
    public static Brush Divider => IsDark ? dividerDark : dividerLight;
    public static Brush SubtleSecondary => IsDark ? subtleSecDark : subtleSecLight;
    public static Brush SubtleTertiary => IsDark ? subtleTerDark : subtleTerLight;
    public static Brush ControlStrong => IsDark ? controlStrongDark : controlStrongLight;
    public static Brush Layer => IsDark ? layerDark : layerLight;
    public static Brush LayerOnMicaAlt => IsDark ? layerAltDark : layerAltLight;
    public static Brush SolidBase => IsDark ? solidBaseDark : solidBaseLight;
    public static Brush SolidLayer => IsDark ? solidLayerDark : solidLayerLight;
    public static Brush Smoke => smokeBrush;
    public static Brush Transparent => transparentBrush;
    public static Color AccentColor
    {
        get => accentColor;
        set
        {
            if (accentColor == value) return;
            accentColor = value;
            accentBrush = new(value);
            accentTextDark = new(Lighten(value, 0.45));
            accentTextLight = new(Darken(value, 0.2));
            onAccentColor = ContrastInk(value);
            onAccentBrush = new(onAccentColor);
        }
    }
    public static Brush Accent => accentBrush;
    public static Brush AccentText => IsDark ? accentTextDark : accentTextLight;
    public static Color OnAccentColor => onAccentColor;
    public static Brush OnAccent => onAccentBrush;

    public static Color ContrastInk(Color background)
    {
        var lum = RelativeLuminance(background);
        var whiteContrast = (1.0 + 0.05) / (lum + 0.05);
        if (whiteContrast >= 4.5) return Colors.White;
        var darkInk = Argb(0xFF, 0x09, 0x0D, 0x16);
        var darkContrast = (lum + 0.05) / (RelativeLuminance(darkInk) + 0.05);
        return darkContrast >= whiteContrast ? darkInk : Colors.White;
    }

    private static double RelativeLuminance(Color color)
    {
        static double Linear(byte c)
        {
            var s = c / 255.0;
            return s <= 0.03928 ? s / 12.92 : Math.Pow((s + 0.055) / 1.055, 2.4);
        }
        return 0.2126 * Linear(color.R) + 0.7152 * Linear(color.G) + 0.0722 * Linear(color.B);
    }
    public static Brush Critical => IsDark ? criticalDark : criticalLight;
    public static Brush Success => IsDark ? successDark : successLight;
    public static Brush Caution => IsDark ? cautionDark : cautionLight;

    public const string MonoFont = "Cascadia Mono, Consolas";
    public static readonly FontFamily Icons = new("Segoe Fluent Icons, Segoe MDL2 Assets");
    public static readonly FontFamily Mono = new(MonoFont);

    private static readonly Dictionary<uint, SolidColorBrush> BrushCache = new(64);

    public static Color Argb(byte a, byte r, byte g, byte b) => Color.FromArgb(a, r, g, b);

    public static SolidColorBrush Solid(Color color)
    {
        var key = ((uint)color.A << 24) | ((uint)color.R << 16) | ((uint)color.G << 8) | color.B;
        if (BrushCache.TryGetValue(key, out var cached)) return cached;
        if (BrushCache.Count >= 256) BrushCache.Clear();
        var brush = new SolidColorBrush(color);
        BrushCache[key] = brush;
        return brush;
    }

    public static Color Hex(string hex, double opacity = 1)
    {
        var digits = hex.TrimStart('#');
        if (digits.Length != 6 || !int.TryParse(digits, NumberStyles.HexNumber, CultureInfo.InvariantCulture, out var value)) return Colors.Gray;
        return Color.FromArgb((byte)Math.Round(255 * Math.Clamp(opacity, 0, 1)), (byte)(value >> 16), (byte)(value >> 8), (byte)value);
    }

    public static SolidColorBrush HexBrush(string hex, double opacity = 1) => Solid(Hex(hex, opacity));

    public static Color Token(string token, double opacity = 1) => Hex(token.StartsWith('#') ? token : Palette.Hex(token), opacity);

    public static string ToHex(Color color) => $"#{color.R:X2}{color.G:X2}{color.B:X2}";

    public static Color Lighten(Color color, double amount) => Color.FromArgb(color.A,
        (byte)(color.R + (255 - color.R) * amount), (byte)(color.G + (255 - color.G) * amount), (byte)(color.B + (255 - color.B) * amount));

    public static Color Darken(Color color, double amount) => Color.FromArgb(color.A,
        (byte)(color.R * (1 - amount)), (byte)(color.G * (1 - amount)), (byte)(color.B * (1 - amount)));


    public static T Id<T>(this T element, string id, string? name = null) where T : FrameworkElement
    {
        AutomationProperties.SetAutomationId(element, id);
        if (name is not null) AutomationProperties.SetName(element, name);
        return element;
    }

    public static T Tip<T>(this T element, string tip) where T : FrameworkElement
    {
        ToolTipService.SetToolTip(element, tip);
        if (string.IsNullOrEmpty(AutomationProperties.GetName(element))) AutomationProperties.SetName(element, tip);
        return element;
    }

    /// Tracks whether an input method is composing uncommitted text in <paramref name="box"/>.
    public static Func<bool> TrackComposition(TextBox box, Action? onCompleted = null)
    {
        var guard = new CompositionGuard();
        box.TextCompositionStarted += (_, _) => guard.Begin();
        box.TextCompositionEnded += (_, _) =>
        {
            if (guard.End()) onCompleted?.Invoke();
        };
        box.LostFocus += (_, _) =>
        {
            if (guard.LoseFocus()) onCompleted?.Invoke();
        };
        return () => guard.IsComposing;
    }

    public static T Margin<T>(this T element, double left, double top, double right, double bottom) where T : FrameworkElement
    {
        element.Margin = new Thickness(left, top, right, bottom);
        return element;
    }

    public static T Margin<T>(this T element, double all) where T : FrameworkElement
    {
        element.Margin = new Thickness(all);
        return element;
    }

    public static T Align<T>(this T element, HorizontalAlignment horizontal = HorizontalAlignment.Stretch,
        VerticalAlignment vertical = VerticalAlignment.Stretch) where T : FrameworkElement
    {
        element.HorizontalAlignment = horizontal;
        element.VerticalAlignment = vertical;
        return element;
    }

    public static T Center<T>(this T element) where T : FrameworkElement => element.Align(HorizontalAlignment.Center, VerticalAlignment.Center);

    public static T Width<T>(this T element, double width) where T : FrameworkElement
    {
        element.Width = width;
        return element;
    }

    public static T Height<T>(this T element, double height) where T : FrameworkElement
    {
        element.Height = height;
        return element;
    }

    public static TextBlock Text(string text, double size = 14, FontWeight? weight = null, Brush? brush = null, bool wrap = false)
    {
        var block = new TextBlock
        {
            Text = text,
            FontSize = size,
            FontWeight = weight ?? FontWeights.Normal,
            Foreground = brush ?? TextPrimary,
            TextTrimming = TextTrimming.CharacterEllipsis,
            TextWrapping = wrap ? TextWrapping.Wrap : TextWrapping.NoWrap,
            VerticalAlignment = VerticalAlignment.Center,
        };
        return block;
    }

    public static TextBlock Caption(string text, Brush? brush = null) => Text(text, 13, null, brush ?? TextSecondary);
    public static TextBlock BodyStrong(string text) => Text(text, 14, FontWeights.SemiBold);
    public static TextBlock Subtitle(string text) => Text(text, 20, FontWeights.SemiBold);
    public static TextBlock Title(string text) => Text(text, 28, FontWeights.SemiBold);

    public static FontIcon Icon(string glyph, double size = 16, Brush? brush = null)
    {
        var icon = new FontIcon { Glyph = glyph, FontSize = size, FontFamily = Icons, VerticalAlignment = VerticalAlignment.Center };
        if (brush is not null) icon.Foreground = brush;
        return icon;
    }

    public static StackPanel Row(double spacing, params UIElement?[] children)
    {
        var panel = new StackPanel { Orientation = Orientation.Horizontal, Spacing = spacing };
        foreach (var child in children) if (child is not null) panel.Children.Add(child);
        return panel;
    }

    public static StackPanel Column(double spacing, params UIElement?[] children)
    {
        var panel = new StackPanel { Orientation = Orientation.Vertical, Spacing = spacing };
        foreach (var child in children) if (child is not null) panel.Children.Add(child);
        return panel;
    }

    public static Grid Columns(string definition, params UIElement?[] children)
    {
        var grid = new Grid { ColumnSpacing = 0 };
        foreach (var part in definition.Split(',', StringSplitOptions.TrimEntries))
        {
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = Length(part) });
        }
        for (var index = 0; index < children.Length; index++)
        {
            if (children[index] is not { } child) continue;
            Grid.SetColumn((FrameworkElement)child, index);
            grid.Children.Add(child);
        }
        return grid;
    }

    public static Grid Rows(string definition, params UIElement?[] children)
    {
        var grid = new Grid();
        foreach (var part in definition.Split(',', StringSplitOptions.TrimEntries))
        {
            grid.RowDefinitions.Add(new RowDefinition { Height = Length(part) });
        }
        for (var index = 0; index < children.Length; index++)
        {
            if (children[index] is not { } child) continue;
            Grid.SetRow((FrameworkElement)child, index);
            grid.Children.Add(child);
        }
        return grid;
    }

    private static GridLength Length(string part) => part switch
    {
        "auto" => GridLength.Auto,
        "*" => new GridLength(1, GridUnitType.Star),
        _ when part.EndsWith('*') => new GridLength(double.Parse(part[..^1], CultureInfo.InvariantCulture), GridUnitType.Star),
        _ => new GridLength(double.Parse(part, CultureInfo.InvariantCulture)),
    };

    public static Border Card(UIElement content, double padding = 16, double radius = 8) => new()
    {
        Child = content,
        Padding = new Thickness(padding),
        CornerRadius = new CornerRadius(radius),
        Background = CardBackground,
        BorderBrush = CardStroke,
        BorderThickness = new Thickness(1),
    };

    public static Button Button(string text, Action click, bool accent = false, string? glyph = null)
    {
        var onAccent = accent ? OnAccent : null;
        var label = Text(text, 14, accent ? FontWeights.SemiBold : null, onAccent);
        if (!accent) label.ClearValue(TextBlock.ForegroundProperty);
        var button = new Button
        {
            Content = glyph is null ? label : Row(8, Icon(glyph, 14, onAccent), label),
            MinHeight = 32,
        };
        if (accent)
        {
            button.Style = (Style)Application.Current.Resources["AccentButtonStyle"];
            button.Foreground = onAccent;
            button.Resources["AccentButtonForeground"] = onAccent;
            button.Resources["AccentButtonForegroundPointerOver"] = onAccent;
            button.Resources["AccentButtonForegroundPressed"] = onAccent;
            button.Resources["AccentButtonBackground"] = Accent;
            button.Resources["AccentButtonBackgroundPointerOver"] = Solid(IsDark ? Lighten(AccentColor, 0.12) : Darken(AccentColor, 0.10));
            button.Resources["AccentButtonBackgroundPressed"] = Solid(IsDark ? Darken(AccentColor, 0.12) : Darken(AccentColor, 0.18));
        }
        AutomationProperties.SetName(button, text);
        button.Click += (_, _) => click();
        return button;
    }

    public static Button IconButton(string glyph, string tip, Action click, double size = 16)
    {
        var button = new Button
        {
            Content = Icon(glyph, size),
            Padding = new Thickness(8, 6, 8, 6),
            Background = Transparent,
            BorderBrush = Transparent,
        };
        button.Tip(tip);
        button.Click += (_, _) => click();
        return button;
    }

    public static Button Subtle(UIElement content, Action click)
    {
        var button = new Button
        {
            Content = content,
            Background = Transparent,
            BorderBrush = Transparent,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            HorizontalAlignment = HorizontalAlignment.Stretch,
            Padding = new Thickness(8, 6, 8, 6),
        };
        button.Click += (_, _) => click();
        return button;
    }

    public static MenuFlyoutItem Item(string text, Action click, string? glyph = null, string? id = null, bool enabled = true)
    {
        var item = new MenuFlyoutItem { Text = text, IsEnabled = enabled };
        if (glyph is not null) item.Icon = new FontIcon { Glyph = glyph, FontFamily = Icons };
        if (id is not null) AutomationProperties.SetAutomationId(item, id);
        item.Click += (_, _) => click();
        return item;
    }

    public static ToggleMenuFlyoutItem Toggle(string text, bool isOn, Action<bool> changed)
    {
        var item = new ToggleMenuFlyoutItem { Text = text, IsChecked = isOn };
        item.Click += (_, _) => changed(item.IsChecked);
        return item;
    }

    public static RadioMenuFlyoutItem Radio(string text, string group, bool isOn, Action pick)
    {
        var item = new RadioMenuFlyoutItem { Text = text, GroupName = group, IsChecked = isOn };
        item.Click += (_, _) => pick();
        return item;
    }

    public static MenuFlyoutSubItem Submenu(string text, string? glyph, params MenuFlyoutItemBase[] items)
    {
        var sub = new MenuFlyoutSubItem { Text = text };
        if (glyph is not null) sub.Icon = new FontIcon { Glyph = glyph, FontFamily = Icons };
        foreach (var item in items) sub.Items.Add(item);
        return sub;
    }

    public static MenuFlyout LazyMenu(Func<MenuFlyout> build)
    {
        var menu = new MenuFlyout();
        if (UsesTintedOverlays) menu.MenuFlyoutPresenterStyle = OverlayStyle<MenuFlyoutPresenter>();
        menu.Opening += (_, _) =>
        {
            if (UsesTintedOverlays) menu.MenuFlyoutPresenterStyle = OverlayStyle<MenuFlyoutPresenter>();
            else menu.ClearValue(MenuFlyout.MenuFlyoutPresenterStyleProperty);
            menu.Items.Clear();
            var built = build();
            var items = built.Items.ToList();
            built.Items.Clear();
            foreach (var item in items)
            {
                menu.Items.Add(item);
            }
        };
        return menu;
    }

    public static MenuFlyout Menu(params MenuFlyoutItemBase?[] items)
    {
        var menu = new MenuFlyout();
        if (UsesTintedOverlays) menu.MenuFlyoutPresenterStyle = OverlayStyle<MenuFlyoutPresenter>();
        foreach (var item in items) if (item is not null) menu.Items.Add(item);
        return menu;
    }

    public static Brush OverlayBackground()
    {
        if (!UsesTintedOverlays) return SolidLayer;
        var neutral = IsDark ? "#232329" : "#FBFAFC";
        return HexBrush(Hsb.Mix(neutral, OverlayTint!, IsDark ? 0.17 : 0.10));
    }

    public static Style OverlayStyle<T>() where T : Control
    {
        var style = new Style(typeof(T));
        style.Setters.Add(new Setter(Control.BackgroundProperty, OverlayBackground()));
        style.Setters.Add(new Setter(Control.BorderBrushProperty, SurfaceStroke));
        style.Setters.Add(new Setter(Control.CornerRadiusProperty, new CornerRadius(12)));
        style.Setters.Add(new Setter(Control.PaddingProperty, new Thickness(6)));
        return style;
    }

    public static MenuFlyoutSeparator Separator() => new();

    public static MenuFlyoutItem Header(string text) => new() { Text = text, IsEnabled = false, FontSize = 12 };

    public static FrameworkElement Unavailable(string glyph, string title, string description, params UIElement[] actions)
    {
        var column = Column(12,
            Icon(glyph, 40, TextTertiary).Center(),
            Subtitle(title).Center(),
            Text(description, 14, null, TextSecondary, wrap: true).Center());
        ((TextBlock)column.Children[2]).TextAlignment = TextAlignment.Center;
        ((TextBlock)column.Children[2]).MaxWidth = 420;
        if (actions.Length > 0) column.Children.Add(Row(8, actions).Center());
        column.Center();
        return column;
    }

    public static ScrollViewer Scroll(UIElement content, bool horizontal = false) => new()
    {
        Content = content,
        HorizontalScrollBarVisibility = horizontal ? ScrollBarVisibility.Auto : ScrollBarVisibility.Disabled,
        HorizontalScrollMode = horizontal ? ScrollMode.Enabled : ScrollMode.Disabled,
        VerticalScrollBarVisibility = horizontal ? ScrollBarVisibility.Disabled : ScrollBarVisibility.Auto,
        VerticalScrollMode = horizontal ? ScrollMode.Disabled : ScrollMode.Enabled,
    };

    public static Microsoft.UI.Xaml.Shapes.Ellipse Dot(Color color, double size = 8) => new()
    {
        Width = size,
        Height = size,
        Fill = Solid(color),
        VerticalAlignment = VerticalAlignment.Center,
    };

    public static void Flyout(FrameworkElement anchor, UIElement content, FlyoutPlacementMode placement = FlyoutPlacementMode.Bottom, Action? closed = null)
    {
        var flyout = new Flyout { Content = content, Placement = placement };
        if (closed is not null) flyout.Closed += (_, _) => closed();
        flyout.ShowAt(anchor);
    }
}

public static class Accent
{
    private static readonly Windows.UI.ViewManagement.UISettings SystemSettings = new();
    public static Color SystemColor => SystemSettings.GetColorValue(Windows.UI.ViewManagement.UIColorType.Accent);

    public static void Apply(ResourceDictionary resources, AppSettings settings)
    {
        var choice = settings.Choice(SettingKey.Accent, AccentChoice.System);
        Color color;
        if (choice.Hex() is { } hex)
        {
            color = Ui.Hex(hex);
        }
        else
        {
            color = SystemColor;
        }
        Ui.AccentColor = color;
        resources["SystemAccentColor"] = color;
        resources["SystemAccentColorLight1"] = Ui.Lighten(color, 0.2);
        resources["SystemAccentColorLight2"] = Ui.Lighten(color, 0.4);
        resources["SystemAccentColorLight3"] = Ui.Lighten(color, 0.6);
        resources["SystemAccentColorDark1"] = Ui.Darken(color, 0.2);
        resources["SystemAccentColorDark2"] = Ui.Darken(color, 0.4);
        resources["SystemAccentColorDark3"] = Ui.Darken(color, 0.6);
    }
}

