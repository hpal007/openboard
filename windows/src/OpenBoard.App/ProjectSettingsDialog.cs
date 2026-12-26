using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using OpenBoard.Core;
using Windows.System;

namespace OpenBoard.App;

public static class ProjectSettingsDialog
{
    public static ContentDialog Build(MainWindow shell, Project project)
    {
        var model = shell.Model;
        var draft = project with { };
        var dialog = new ContentDialog
        {
            Title = "Project Settings",
            PrimaryButtonText = "Save",
            CloseButtonText = "Cancel",
            DefaultButton = ContentDialogButton.Primary,
        }.Id("project-settings");
        dialog.Resources["ContentDialogMaxWidth"] = 640.0;
        dialog.Resources["ContentDialogMaxHeight"] = 900.0;

        var tile = new ContentControl { Content = Parts.ProjectIcon(draft, 40) };
        var name = new TextBox { Text = draft.Name, PlaceholderText = "Name", FontSize = 18, FontWeight = FontWeights.SemiBold }.Id("project-settings-name");
        var keyHint = Ui.Caption($"Tasks show as {draft.Key.ToUpperInvariant()}-12");
        var key = new TextBox { Header = "Key", Text = draft.Key, MaxLength = 5, CharacterCasing = CharacterCasing.Upper }
            .Tip("1 to 5 letters or digits, starting with a letter").Id("project-settings-key");
        var notes = new TextBox
        {
            Header = "Description",
            PlaceholderText = "What this project is for",
            Text = draft.Notes,
            AcceptsReturn = true,
            TextWrapping = TextWrapping.Wrap,
            MinHeight = 60,
            MaxHeight = 110,
        }.Id("project-settings-description");
        name.TextChanged += (_, _) => draft.Name = name.Text;
        key.TextChanged += (_, _) =>
        {
            draft.Key = key.Text;
            keyHint.Text = $"Tasks show as {draft.Key.ToUpperInvariant()}-12";
        };
        notes.TextChanged += (_, _) => draft.Notes = notes.Text;

        var icons = IconPicker.Build(shell, draft, icon =>
        {
            draft.Icon = icon;
            tile.Content = Parts.ProjectIcon(draft, 40);
        }, compact: true);

        var labels = new StackPanel { Spacing = 6 };
        var original = model.LabelsFor(project.Id).ToDictionary(label => label.Id);
        var pending = original.Values.Select(label => label with { }).ToList();
        var deleted = new List<string>();
        var newColor = "blue";

        var newName = new TextBox { PlaceholderText = "New label" }.Id("project-settings-new-label");
        var error = Ui.Text("", wrap: true);
        bool SaveSettings()
        {
            var edits = pending.Where(label => label.Id.Length == 0 || label != original[label.Id]).ToList();
            if (!string.IsNullOrWhiteSpace(newName.Text))
                edits.Add(new TaskLabel { ProjectId = project.Id, Name = newName.Text.Trim(), Color = newColor });
            try
            {
                model.Store.SaveProjectLabels(draft, edits, deleted);
                model.Reload();
                return true;
            }
            catch (CoreException failure)
            {
                error.Text = failure.UserMessage;
                error.StartBringIntoView();
                return false;
            }
        }

        var theme = Ui.Button("Edit Theme…", () =>
        {
            if (!SaveSettings()) return;
            dialog.Hide();
            model.ProjectBeingEdited = null;
            model.EditTheme(draft);
        }, glyph: "").Id("project-settings-theme");
        var newDot = ColorButton(() => newColor, color => newColor = color);
        Button add = new Button { Content = "Add" }.Id("project-settings-add-label");
        void AddLabel()
        {
            if (newName.Text.Trim().Length == 0) return;
            pending.Add(new TaskLabel { ProjectId = project.Id, Name = newName.Text.Trim(), Color = newColor });
            newName.Text = "";
            RenderLabels();
        }
        add.Click += (_, _) => AddLabel();
        var isNewNameComposing = Ui.TrackComposition(newName);
        newName.KeyDown += (_, e) =>
        {
            if (e.Key != VirtualKey.Enter) return;
            // Unhandled, Enter would press Save and drop the name being composed.
            e.Handled = true;
            if (isNewNameComposing()) return;
            AddLabel();
        };

        void RenderLabels()
        {
            labels.Children.Clear();
            foreach (var label in pending)
            {
                var field = new TextBox { Text = label.Name }.Id($"label-name-{label.Name}");
                field.TextChanged += (_, _) => label.Name = field.Text;
                var isNameComposing = Ui.TrackComposition(field);
                field.KeyDown += (_, e) =>
                {
                    // Unhandled, Enter or Escape would submit or close Project Settings before the input method finishes.
                    if (CompositionGuard.ShouldSuppressKey(isNameComposing(), e.Key is VirtualKey.Enter or VirtualKey.Escape)) e.Handled = true;
                };
                var dot = ColorButton(() => label.Color, color => label.Color = color);
                var delete = Ui.IconButton("", "Delete label", () =>
                {
                    pending.RemoveAt(pending.FindIndex(item => ReferenceEquals(item, label)));
                    if (label.Id.Length > 0) deleted.Add(label.Id);
                    RenderLabels();
                }, 12).Id($"label-delete-{label.Name}");
                labels.Children.Add(Ui.Columns("auto,*,auto", dot.Margin(0, 0, 8, 0), field, delete.Margin(6, 0, 0, 0)));
            }
            labels.Children.Add(Ui.Columns("auto,*,auto", newDot.Margin(0, 0, 8, 0), newName, add.Margin(6, 0, 0, 0)));
        }
        RenderLabels();

        var content = Ui.Column(16,
            Ui.Columns("auto,*", tile.Margin(0, 0, 12, 0), Ui.Column(4, name, keyHint)),
            key,
            notes,
            Section("Icon", icons),
            Section("Theme", Ui.Column(6, theme, Ui.Caption("Opens beside the sidebar: colors, light or dark, intensity, and grain, shown live."))),
            Section("Labels", labels), error);
        content.Width = 520;
        dialog.Content = new ScrollViewer { Content = content, MaxHeight = 620, Padding = new Thickness(0, 0, 12, 0) };
        dialog.PrimaryButtonClick += (_, e) =>
        {
            if (!SaveSettings()) e.Cancel = true;
        };
        return dialog;
    }

    private static FrameworkElement Section(string title, UIElement content) =>
        Ui.Column(8, Ui.Text(title, 14, FontWeights.SemiBold), content);

    public static Button ColorButton(Func<string> color, Action<string> pick)
    {
        var button = new Button
        {
            Content = Ui.Dot(Ui.Token(color()), 14),
            Padding = new Thickness(8),
            MinWidth = 0,
        }.Tip("Label color");
        button.Click += (_, _) =>
        {
            var flyout = new Flyout();
            flyout.Content = Swatches(color(), token =>
            {
                pick(token);
                button.Content = Ui.Dot(Ui.Token(token), 14);
                flyout.Hide();
            });
            flyout.ShowAt(button);
        };
        return button;
    }

    public static FrameworkElement Swatches(string selected, Action<string> pick)
    {
        var row = Ui.Row(8);
        foreach (var token in Palette.Tokens)
        {
            var dot = new Border
            {
                Width = 22,
                Height = 22,
                CornerRadius = new CornerRadius(11),
                Background = Ui.Solid(Ui.Token(token)),
                BorderBrush = token == selected ? Ui.TextPrimary : Ui.Transparent,
                BorderThickness = new Thickness(2),
            };
            var button = new Button { Content = dot, Padding = new Thickness(0), Background = Ui.Transparent, BorderThickness = new Thickness(0), MinWidth = 0 }
                .Tip(Palette.Title(token)).Id($"swatch-{token}");
            button.Click += (_, _) => pick(token);
            row.Children.Add(button);
        }
        return row;
    }
}
