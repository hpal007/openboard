using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using OpenBoard.Core;
using Windows.System;

namespace OpenBoard.App;

public static class NewProjectPage
{
    private static FrameworkElement? page;
    private static TextBox? keyBox;
    private static TextBlock? keyHint;
    private static Button? iconButton;
    private static AppModel? owner;

    public static FrameworkElement Build(MainWindow shell)
    {
        var model = shell.Model;
        if (model.ProjectDraft is not { } draft)
        {
            page = null;
            return Ui.Unavailable("", "New Project", "Each project gets its own page, colors, and task ids.",
                Ui.Button("New Project…", model.BeginNewProject, accent: true));
        }
        if (page is not null && owner == model)
        {
            Update(shell);
            return page;
        }
        owner = model;

        var name = new TextBox { Header = "Name", PlaceholderText = "Project name", Text = draft.Name }.Id("new-project-name");
        name.TextChanged += (_, _) =>
        {
            model.EditDraft(project => project with { Name = name.Text });
            Update(shell);
        };
        var isNameComposing = Ui.TrackComposition(name);
        name.KeyDown += (_, e) =>
        {
            // Enter and Escape belong to the input method until its text is in.
            if (CompositionGuard.ShouldSuppressKey(isNameComposing(), e.Key is VirtualKey.Enter or VirtualKey.Escape))
            {
                e.Handled = true;
                return;
            }
            if (isNameComposing()) return;
            if (e.Key == VirtualKey.Enter) Create(shell);
            if (e.Key == VirtualKey.Escape) model.CancelNewProject();
        };
        name.Loaded += (_, _) => name.Focus(FocusState.Programmatic);

        keyBox = new TextBox { Header = "Key", MaxLength = 10, CharacterCasing = CharacterCasing.Upper }.Id("new-project-key");
        keyBox.TextChanged += (_, _) =>
        {
            if (keyBox.FocusState == FocusState.Unfocused) return;
            model.DraftKeyEdited = keyBox.Text.Length > 0;
            model.EditDraft(project => project with { Key = keyBox.Text });
            Update(shell);
        };
        keyHint = Ui.Caption("", shell.Sidebar.SecondaryInk);

        iconButton = new Button { Padding = new Microsoft.UI.Xaml.Thickness(10, 6, 12, 6) }.Id("new-project-icon");
        iconButton.Click += (_, _) => model.IconEditorProjectId = AppModel.DraftId;
        var theme = Ui.Button("Choose a Theme…", () => model.ThemeEditorProjectId = AppModel.DraftId, glyph: "").Id("new-project-theme");

        var create = Ui.Button("Create Project", () => Create(shell), accent: true).Id("new-project-create");
        create.HorizontalAlignment = HorizontalAlignment.Stretch;
        var cancel = Ui.Button("Cancel", model.CancelNewProject).Id("new-project-cancel");
        cancel.HorizontalAlignment = HorizontalAlignment.Stretch;

        var column = Ui.Column(14,
            Ui.Text("New Project", 20, FontWeights.SemiBold, shell.Sidebar.PrimaryInk),
            Ui.Text("Each project gets its own page, colors, and task ids.", 13, null, shell.Sidebar.SecondaryInk, wrap: true),
            name,
            Ui.Column(4, keyBox, keyHint),
            Ui.Row(8, iconButton, theme),
            Ui.Columns("*,8,*", create, null, cancel));
        column.Margin = new Thickness(16, 12, 16, 16);
        var scroll = Ui.Scroll(column);
        page = scroll;
        shell.Sidebar.RegisterDraftAnchors(iconButton, column);
        Update(shell);
        return page;
    }

    public static void Update(MainWindow shell)
    {
        var model = shell.Model;
        if (model.ProjectDraft is not { } draft || keyBox is null || keyHint is null || iconButton is null) return;
        var key = model.DraftKey;
        if (!model.DraftKeyEdited)
        {
            keyBox.PlaceholderText = key.Length == 0 ? "KEY" : key;
        }
        keyHint.Text = $"Tasks show as {(key.Length == 0 ? "KEY" : key)}-12";
        iconButton.Content = Ui.Row(8, Parts.ProjectIcon(draft, 16, foreground: shell.Sidebar.PrimaryInk), Ui.Text("Icon", brush: shell.Sidebar.PrimaryInk));
    }

    private static void Create(MainWindow shell)
    {
        var model = shell.Model;
        if (model.ProjectDraft is not { } draft || draft.Name.Trim().Length == 0)
        {
            shell.ShowError("A project needs a name.");
            return;
        }
        if (model.CreateDraftProject()) page = null;
    }
}
