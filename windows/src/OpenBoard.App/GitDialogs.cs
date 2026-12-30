using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using OpenBoard.Core;
using Windows.ApplicationModel.DataTransfer;
using Windows.System;

namespace OpenBoard.App;

internal static class GitDialogs
{
    public static async Task Repository(MainWindow shell, Project project)
    {
        var model = shell.Model;
        if (model.Attempt(() => model.Store.Repository(project.Id)) is not { } current) return;
        var path = new TextBox { Header = L10n.Get("Git_WorkingTree"), FlowDirection = FlowDirection.LeftToRight, Text = current, PlaceholderText = @"C:\Projects\example" }.Id("repository-path");
        var error = Ui.Text("", wrap: true);
        var dialog = new ContentDialog
        {
            Title = L10n.Format("Git_RepositoryTitle", project.Name),
            Content = Ui.Column(8, path, Ui.Caption(L10n.Get("Git_RepositoryHint")), error),
            PrimaryButtonText = L10n.Get("Common_Save"), CloseButtonText = L10n.Get("Common_Cancel"),
        };
        dialog.PrimaryButtonClick += (_, e) =>
        {
            try { model.Store.SetRepository(project.Id, string.IsNullOrWhiteSpace(path.Text) ? null : path.Text.Trim()); }
            catch (CoreException ex) { error.Text = ex.UserMessage; e.Cancel = true; }
        };
        await shell.ShowDialog(dialog);
    }

    public static void RenderCommit(MainWindow shell, StackPanel panel, TaskItem task)
    {
        panel.Children.Clear();
        var edit = Ui.Button(task.CommitId is null ? L10n.Get("Git_LinkCommit") : L10n.Get("Git_ChangeCommit"), () => _ = Edit(shell, task)).Id("panel-commit-edit");
        panel.Children.Add(Ui.Columns("*,auto", Ui.BodyStrong(L10n.Get("Git_Commit")), edit));
        if (task.CommitId is not { } id) return;
        var copy = Ui.IconButton("", L10n.Get("Git_CopyCommit"), () =>
        {
            var data = new DataPackage();
            data.SetText(id);
            Clipboard.SetContent(data);
        });
        var details = Ui.Button(id[..Math.Min(7, id.Length)], () => _ = ShowDetails(shell, task.ProjectId, id)).Tip(id);
        panel.Children.Add(Ui.Row(6, details, copy));
        if (task.CommitDate is { } date) panel.Children.Add(Ui.Caption(date));
    }

    private static async Task Edit(MainWindow shell, TaskItem task)
    {
        var input = new TextBox { Header = L10n.Get("Git_CommitId"), Text = task.CommitId ?? "", PlaceholderText = L10n.Get("Git_CommitPlaceholder") }.Id("commit-id");
        var error = Ui.Text("", wrap: true);
        var dialog = new ContentDialog
        {
            Title = L10n.Get("Git_LinkCommitTitle"),
            Content = Ui.Column(8, input, Ui.Text(L10n.Get("Git_LinkCommitHint"), wrap: true), error),
            PrimaryButtonText = L10n.Get("Common_Save"), SecondaryButtonText = task.CommitId is null ? "" : L10n.Get("Git_Unlink"), CloseButtonText = L10n.Get("Common_Cancel"),
        };
        void Save(string? id, ContentDialogButtonClickEventArgs e)
        {
            try { shell.Model.Store.SetCommit(task, id); }
            catch (CoreException ex) { error.Text = ex.UserMessage; e.Cancel = true; }
        }
        dialog.PrimaryButtonClick += (_, e) =>
        {
            if (string.IsNullOrWhiteSpace(input.Text)) { error.Text = L10n.Get("Git_EnterCommit"); e.Cancel = true; return; }
            Save(input.Text.Trim(), e);
        };
        dialog.SecondaryButtonClick += (_, e) => Save(null, e);
        if (await shell.ShowDialog(dialog) != ContentDialogResult.None) shell.Model.ReloadTasks();
    }

    private static async Task ShowDetails(MainWindow shell, string projectId, string id)
    {
        var model = shell.Model;
        CommitDetails details;
        try { details = await Task.Run(() => model.Store.CommitDetails(projectId, id)); }
        catch (CoreException ex) { model.ErrorMessage = ex.UserMessage; return; }
        var text = new TextBlock { Text = details.Text, IsTextSelectionEnabled = true, FontFamily = new Microsoft.UI.Xaml.Media.FontFamily("Consolas") };
        var scroll = Ui.Scroll(text);
        scroll.HorizontalScrollBarVisibility = ScrollBarVisibility.Auto;
        scroll.HorizontalScrollMode = ScrollMode.Enabled;
        scroll.MaxHeight = 480;
        var dialog = new ContentDialog { Title = id[..Math.Min(7, id.Length)], Content = scroll, CloseButtonText = L10n.Get("Common_Close") };
        if (Uri.TryCreate(details.GithubUrl, UriKind.Absolute, out var url) && url.Scheme == "https" && url.Host == "github.com")
        {
            dialog.PrimaryButtonText = L10n.Get("Git_OpenOnGitHub");
            if (await shell.ShowDialog(dialog) == ContentDialogResult.Primary) await Launcher.LaunchUriAsync(url);
        }
        else await shell.ShowDialog(dialog);
    }
}
