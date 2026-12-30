using Microsoft.UI.Text;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using OpenBoard.Core;
using Windows.Graphics;

namespace OpenBoard.App;

internal sealed class RecoveryWindow : Window
{
    private readonly ScrollViewer page = Ui.Scroll(new Grid());

    public RecoveryWindow(AppSettings settings)
    {
        Title = L10n.Get("Common_AppName");
        ExtendsContentIntoTitleBar = true;
        AppIcon.Apply(this, settings);
        AppWindow.TitleBar.ButtonForegroundColor = Ui.TextPrimaryColor;
        AppWindow.TitleBar.ButtonInactiveForegroundColor = Ui.TextPrimaryColor;
        var title = Ui.Row(10, new Image { Width = 16, Height = 16, Source = AppIcon.Source(settings) }, Ui.Caption(Title));
        title.Margin = new Thickness(16, 0, 0, 0);
        title.VerticalAlignment = VerticalAlignment.Center;
        var drag = new Grid { Background = Ui.Transparent, Children = { title } };
        var root = Ui.Rows("42,*", drag, page);
        root.Background = Ui.SolidBase;
        root.FlowDirection = L10n.IsRtl ? FlowDirection.RightToLeft : FlowDirection.LeftToRight;
        root.RequestedTheme = Ui.IsDark ? ElementTheme.Dark : ElementTheme.Light;
        Content = root;
        SetTitleBar(drag);
        root.Loaded += (_, _) => Place(root.XamlRoot.RasterizationScale);
    }

    private void Place(double scale)
    {
        var area = DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Nearest).WorkArea;
        var width = Math.Min(area.Width, (int)(544 * scale));
        var height = Math.Min(area.Height, (int)(444 * scale));
        AppWindow.MoveAndResize(new RectInt32(area.X + (area.Width - width) / 2,
            area.Y + (area.Height - height) / 2, width, height));
    }

    public void ShowFailure(string path, Exception error, Action retry, bool retried)
    {
        var amber = Ui.IsDark ? "#FFCB67" : "#925300";
        var warning = new Border
        {
            Width = 44, Height = 44, CornerRadius = new CornerRadius(12),
            Background = Ui.HexBrush(amber, 0.12),
            Child = Ui.Icon("\uE7BA", 23, Ui.HexBrush(amber)),
        };
        var heading = Ui.Columns("auto,*", warning,
            Ui.Text(L10n.Get(retried ? "Recovery_TitleAgain" : "Recovery_Title"), 23, FontWeights.SemiBold, wrap: true));
        heading.ColumnSpacing = 14;
        var hint = Recovery.Hint(error.Message);
        var file = Path.GetFullPath(path);
        var directory = Path.GetDirectoryName(file)!;
        var backups = Backups.Folder(file);
        var feedback = Ui.Text("", 13, wrap: true);
        feedback.Visibility = Visibility.Collapsed;
        var folders = Ui.Column(4,
            Folder(feedback, "\uE8A5", L10n.Ltr(Path.GetFileName(file)), L10n.Ltr(directory), L10n.Get("Recovery_OpenFolder"), directory),
            Folder(feedback, "\uE81C", L10n.Get("Settings_Section_Backups"), L10n.Get(Directory.Exists(backups) ? "Recovery_BrowseCopies" : "Recovery_NoBackups"),
                L10n.Get("Recovery_ViewBackups"), backups));
        var message = Ui.Text($"{error.Message}\n{L10n.Ltr(file)}", 13, wrap: true);
        message.IsTextSelectionEnabled = true;
        var details = new Expander
        {
            Header = L10n.Get("Recovery_Details"), Content = message,
            HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Stretch,
        };
        var again = Ui.Button(L10n.Get("Recovery_Retry"), retry, accent: true, glyph: "\uE72C").Id("startup-retry");
        var close = Ui.Button(L10n.Get("Common_Close"), Close);
        close.MinWidth = again.MinWidth = 100;
        var actions = Ui.Row(8, close, again);
        actions.HorizontalAlignment = HorizontalAlignment.Right;
        var body = Ui.Column(16, Ui.Column(8, heading, Ui.Text(hint, 14, brush: Ui.TextSecondary, wrap: true)),
            Ui.Column(4, folders, details), feedback, actions);
        body.Margin = new Thickness(28, 12, 28, 24);
        page.Content = body;
    }

    private static Border Folder(TextBlock feedback, string glyph, string title, string description, string action, string path)
    {
        var open = Ui.Button(action, () =>
        {
            try { Explorer.Open(path); }
            catch (Exception ex) when (ex is System.ComponentModel.Win32Exception or InvalidOperationException)
            {
                feedback.Text = ex.Message;
                feedback.Visibility = Visibility.Visible;
            }
        });
        open.IsEnabled = Directory.Exists(path);
        open.MinWidth = 116;
        var row = Ui.Columns("auto,*,auto", Ui.Icon(glyph, 18),
            Ui.Column(2, Ui.Text(title, 14, FontWeights.SemiBold, wrap: true),
                Ui.Text(description, 13, brush: Ui.TextSecondary, wrap: true)), open);
        row.ColumnSpacing = 14;
        return Ui.Card(row, 12);
    }
}
