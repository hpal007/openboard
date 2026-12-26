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
        var path = new TextBox { Header = "Local working tree", Text = current, PlaceholderText = @"C:\Projects\example" }.Id("repository-path");
        var error = Ui.Text("", wrap: true);
        var dialog = new ContentDialog
        {
            Title = $"Git repository for {project.Name}",
            Content = Ui.Column(8, path, Ui.Caption("Leave blank to unlink. This path stays on this computer."), error),
            PrimaryButtonText = "Save", CloseButtonText = "Cancel",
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
        var edit = Ui.Button(task.CommitId is null ? "Link commit…" : "Change…", () => _ = Edit(shell, task)).Id("panel-commit-edit");
        panel.Children.Add(Ui.Columns("*,auto", Ui.BodyStrong("Git commit"), edit));
        if (task.CommitId is not { } id) return;
        var copy = Ui.IconButton("", "Copy full commit ID", () =>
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
        var input = new TextBox { Header = "Commit ID", Text = task.CommitId ?? "", PlaceholderText = "Short or full hash" }.Id("commit-id");
        var error = Ui.Text("", wrap: true);
        var dialog = new ContentDialog
        {
            Title = "Link Git commit",
            Content = Ui.Column(8, input, Ui.Text("Choose the local working tree from the project’s Git Repository menu.", wrap: true), error),
            PrimaryButtonText = "Save", SecondaryButtonText = task.CommitId is null ? "" : "Unlink", CloseButtonText = "Cancel",
        };
        void Save(string? id, ContentDialogButtonClickEventArgs e)
        {
            try { shell.Model.Store.SetCommit(task, id); }
            catch (CoreException ex) { error.Text = ex.UserMessage; e.Cancel = true; }
        }
        dialog.PrimaryButtonClick += (_, e) =>
        {
            if (string.IsNullOrWhiteSpace(input.Text)) { error.Text = "Enter a commit ID."; e.Cancel = true; return; }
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
        var dialog = new ContentDialog { Title = id[..Math.Min(7, id.Length)], Content = scroll, CloseButtonText = "Close" };
        if (Uri.TryCreate(details.GithubUrl, UriKind.Absolute, out var url) && url.Scheme == "https" && url.Host == "github.com")
        {
            dialog.PrimaryButtonText = "Open on GitHub";
            if (await shell.ShowDialog(dialog) == ContentDialogResult.Primary) await Launcher.LaunchUriAsync(url);
        }
        else await shell.ShowDialog(dialog);
    }
}
