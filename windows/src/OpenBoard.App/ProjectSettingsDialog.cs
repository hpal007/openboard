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
            Title = L10n.Get("ProjectSettings_Title"),
            PrimaryButtonText = L10n.Get("Common_Save"),
            CloseButtonText = L10n.Get("Common_Cancel"),
            DefaultButton = ContentDialogButton.Primary,
        }.Id("project-settings");
        dialog.Resources["ContentDialogMaxWidth"] = 640.0;
        dialog.Resources["ContentDialogMaxHeight"] = 900.0;

        var tile = new ContentControl { Content = Parts.ProjectIcon(draft, 40) };
        var name = new TextBox { Text = draft.Name, PlaceholderText = L10n.Get("Common_Name"), FontSize = 18, FontWeight = FontWeights.SemiBold }.Id("project-settings-name");
        var keyHint = Ui.Caption(L10n.Format("NewProject_KeyHint", L10n.Ltr($"{draft.Key.ToUpperInvariant()}-12")));
        var keyLabel = Ui.Text(L10n.Get("NewProject_KeyHeader"), 14);
        var key = new TextBox { Text = draft.Key, MaxLength = 5, CharacterCasing = CharacterCasing.Upper, FlowDirection = FlowDirection.LeftToRight }
            .Tip(L10n.Get("ProjectSettings_KeyTip")).Id("project-settings-key");
        var notes = new TextBox
        {
            Header = L10n.Get("Common_Description"),
            PlaceholderText = L10n.Get("ProjectSettings_DescPlaceholder"),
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
            keyHint.Text = L10n.Format("NewProject_KeyHint", L10n.Ltr($"{draft.Key.ToUpperInvariant()}-12"));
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

        var newName = new TextBox { PlaceholderText = L10n.Get("ProjectSettings_NewLabelPlaceholder") }.Id("project-settings-new-label");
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

        var theme = Ui.Button(L10n.Get("Cmd_EditTheme"), () =>
        {
            if (!SaveSettings()) return;
            dialog.Hide();
            model.ProjectBeingEdited = null;
            model.EditTheme(draft);
        }, glyph: "").Id("project-settings-theme");
        var newDot = ColorButton(() => newColor, color => newColor = color);
        Button add = new Button { Content = L10n.Get("Common_Add") }.Id("project-settings-add-label");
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
                var delete = Ui.IconButton("", L10n.Get("ProjectSettings_DeleteLabelTip"), () =>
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
            Ui.Column(4, keyLabel, key),
            notes,
            Section(L10n.Get("ProjectSettings_SectionIcon"), icons),
            Section(L10n.Get("ProjectSettings_SectionTheme"), Ui.Column(6, theme, Ui.Caption(L10n.Get("ProjectSettings_ThemeHint")))),
            Section(L10n.Get("ProjectSettings_SectionLabels"), labels),
            Section(L10n.Get("Settings_Tab_Connectors"), new ConnectorPanel(model.Store, shell, project.Id)), error);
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
        }.Tip(L10n.Get("ProjectSettings_LabelColorTip"));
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
