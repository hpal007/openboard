using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using OpenBoard.Core;

namespace OpenBoard.App;

public static class IconPicker
{
    public static FrameworkElement Build(MainWindow shell, Project project, Action<string> pick, bool compact = false)
    {
        var current = project.Icon;
        var iconTiles = new Dictionary<string, FrameworkElement>(StringComparer.OrdinalIgnoreCase);

        var tabs = new SelectorBar();
        var emojiTab = new SelectorBarItem { Text = L10n.Get("IconPicker_EmojiTab") }.Id("icon-tab-emoji");
        var iconTab = new SelectorBarItem { Text = L10n.Get("IconPicker_IconTab") }.Id("icon-tab-icon");
        tabs.Items.Add(emojiTab);
        tabs.Items.Add(iconTab);

        var emojiGrid = Grid(emoji: true);
        emojiGrid.Id("icon-emoji-grid");
        var iconGrid = Grid(emoji: false);
        iconGrid.Id("icon-symbol-grid");
        var search = new TextBox { PlaceholderText = L10n.Get("Common_Search") }.Id("icon-search");
        var categories = new Grid();
        var emojiPane = new Grid { RowSpacing = 6 };
        emojiPane.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        emojiPane.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        emojiPane.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        emojiPane.Children.Add(search);
        Microsoft.UI.Xaml.Controls.Grid.SetRow(emojiGrid, 1);
        emojiPane.Children.Add(emojiGrid);
        Microsoft.UI.Xaml.Controls.Grid.SetRow(categories, 2);
        emojiPane.Children.Add(categories);

        emojiGrid.ItemsSource = EmojiCatalog.All.ToList();
        var symbolSearch = new TextBox { PlaceholderText = L10n.Get("IconPicker_SearchIcons") }.Id("icon-symbol-search");
        var empty = Ui.Caption(L10n.Get("IconPicker_NoMatches"));
        var symbols = Ui.Rows("auto,*", symbolSearch, new Grid { Children = { iconGrid, empty } });
        symbols.RowSpacing = 6;
        void FilterSymbols()
        {
            iconTiles.Clear();
            iconGrid.Items.Clear();
            foreach (var name in ProjectIcons.Search(symbolSearch.Text))
            {
                var tile = new Grid
                {
                    Width = 34, Height = 34, Background = Ui.Transparent, Tag = name,
                    Children = { Parts.ProjectIconGlyph(name, project.Color, 16) },
                }.Tip(name);
                iconTiles[name] = tile;
                iconGrid.Items.Add(tile);
            }
            empty.Visibility = iconTiles.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
            Select();
        }
        symbolSearch.TextChanged += (_, _) => FilterSymbols();
        FilterSymbols();
        void Select()
        {
            emojiGrid.SelectedItem = ProjectIcons.IsEmoji(current) ? current : null;
            iconGrid.SelectedItem = !ProjectIcons.IsEmoji(current) && current.Length > 0 && iconTiles.TryGetValue(current, out var found) ? found : null;
        }

        void Pick(string icon)
        {
            current = icon;
            pick(icon);
            Select();
        }
        emojiGrid.ItemClick += (_, e) => Pick((string)e.ClickedItem);
        iconGrid.ItemClick += (_, e) =>
        {
            if (e.ClickedItem is FrameworkElement { Tag: string name }) Pick(name);
        };
        search.TextChanged += (_, _) =>
        {
            var query = search.Text.Trim();
            emojiGrid.ItemsSource = query.Length == 0 ? EmojiCatalog.All.ToList() : EmojiCatalog.Search(query);
            Select();
        };

        for (var index = 0; index < EmojiCatalog.Categories.Count; index++)
        {
            var category = EmojiCatalog.Categories[index];
            categories.ColumnDefinitions.Add(new ColumnDefinition());
            var button = new Button
            {
                Content = Ui.Icon(category.Glyph, 14, Ui.TextSecondary),
                HorizontalAlignment = HorizontalAlignment.Stretch,
                Background = Ui.Transparent,
                BorderThickness = new Thickness(0),
                Padding = new Thickness(0, 5, 0, 5),
            }.Tip(category.Name).Id($"icon-category-{category.Id}");
            button.Click += (_, _) =>
            {
                if (search.Text.Length > 0) search.Text = "";
                if (category.Emoji.FirstOrDefault() is { } first) emojiGrid.ScrollIntoView(first, ScrollIntoViewAlignment.Leading);
            };
            Microsoft.UI.Xaml.Controls.Grid.SetColumn(button, index);
            categories.Children.Add(button);
        }

        var clear = Ui.IconButton("", L10n.Get("IconPicker_RemoveTip"), () => Pick(""), 12).Id("icon-clear");
        var body = new Grid { Height = compact ? 280 : 330 };
        body.Children.Add(emojiPane);
        body.Children.Add(symbols);
        void ShowTab()
        {
            var showsEmoji = tabs.SelectedItem == emojiTab;
            emojiPane.Visibility = showsEmoji ? Visibility.Visible : Visibility.Collapsed;
            symbols.Visibility = showsEmoji ? Visibility.Collapsed : Visibility.Visible;
        }
        tabs.SelectionChanged += (_, _) => ShowTab();
        tabs.SelectedItem = ProjectIcons.IsEmoji(current) ? emojiTab : iconTab;
        ShowTab();
        Select();

        var root = Ui.Column(8, Ui.Columns("*,auto", tabs, clear), body);
        root.Width = compact ? 300 : 316;
        root.Padding = compact ? new Thickness(0) : new Thickness(12);
        root.Id("icon-picker", L10n.Get("IconPicker_AccessibleName"));
        return root;
    }

    private static GridView Grid(bool emoji)
    {
        var style = new Style(typeof(GridViewItem));
        style.Setters.Add(new Setter(FrameworkElement.WidthProperty, 34.0));
        style.Setters.Add(new Setter(FrameworkElement.HeightProperty, 34.0));
        style.Setters.Add(new Setter(FrameworkElement.MinWidthProperty, 34.0));
        style.Setters.Add(new Setter(FrameworkElement.MinHeightProperty, 34.0));
        style.Setters.Add(new Setter(FrameworkElement.MarginProperty, new Thickness(1)));
        style.Setters.Add(new Setter(Control.PaddingProperty, new Thickness(0)));
        style.Setters.Add(new Setter(Control.HorizontalContentAlignmentProperty, HorizontalAlignment.Center));
        style.Setters.Add(new Setter(Control.VerticalContentAlignmentProperty, VerticalAlignment.Center));
        style.Setters.Add(new Setter(Control.FontSizeProperty, emoji ? 20.0 : 16.0));
        if (!emoji) style.Setters.Add(new Setter(Control.FontFamilyProperty, Ui.Icons));
        else style.Setters.Add(new Setter(Control.FontFamilyProperty, new Microsoft.UI.Xaml.Media.FontFamily("Segoe UI Emoji")));
        return new GridView
        {
            SelectionMode = ListViewSelectionMode.Single,
            IsItemClickEnabled = true,
            ItemContainerStyle = style,
            Padding = new Thickness(0),
        };
    }
}
