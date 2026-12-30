using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using OpenBoard.Core;
using Windows.Storage.Pickers;

namespace OpenBoard.App;

public static class DataTransfer
{
    private static string? TestFile(MainWindow shell) =>
        shell.Launch.IsTest && Environment.GetEnvironmentVariable("APP_PICK_FILE") is { Length: > 0 } file ? file : null;

    public static Task Export(MainWindow shell, Window? owner = null) =>
        Save(shell, owner, $"OpenBoard Export {Day.Today}", () => shell.Model.ExportJson());

    public static Task ExportProject(MainWindow shell, Project project) =>
        Save(shell, null, $"{project.Name} {Day.Today}", () => shell.Model.ExportProjectJson(project));

    private static async Task Save(MainWindow shell, Window? owner, string name, Func<string?> json)
    {
        if (shell.IsClosing) return;
        string? path = TestFile(shell);
        if (path is null)
        {
            var picker = new FileSavePicker { SuggestedFileName = Clean(name), SuggestedStartLocation = PickerLocationId.DocumentsLibrary };
            picker.FileTypeChoices.Add("JSON", new List<string> { ".json" });
            WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(owner ?? shell));
            var file = await picker.PickSaveFileAsync();
            path = file?.Path;
        }
        if (shell.IsClosing || path is null || json() is not { } text) return;
        try
        {
            var temp = path + ".tmp";
            await File.WriteAllTextAsync(temp, text);
            File.Move(temp, path, true);
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            if (!shell.IsClosing) shell.ShowError(error.Message);
        }
    }

    private static string Clean(string name) =>
        string.Concat(name.Select(character => Path.GetInvalidFileNameChars().Contains(character) ? '-' : character));

    public static async Task Import(MainWindow shell, Window? owner = null)
    {
        if (shell.IsClosing) return;
        string? path = TestFile(shell);
        if (path is null)
        {
            var picker = new FileOpenPicker { SuggestedStartLocation = PickerLocationId.DocumentsLibrary };
            picker.FileTypeFilter.Add(".json");
            WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(owner ?? shell));
            var file = await picker.PickSingleFileAsync();
            path = file?.Path;
        }
        if (shell.IsClosing || path is null) return;
        string json;
        try
        {
            json = await File.ReadAllTextAsync(path);
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            if (!shell.IsClosing) shell.ShowError(error.Message);
            return;
        }
        if (shell.IsClosing) return;
        using var _ = shell.HideOwnedSecondary();
        shell.Activate();
        var question = new ContentDialog
        {
            Title = L10n.Format("Transfer_ImportQuestionTitle", L10n.Ltr(Path.GetFileName(path))),
            Content = new TextBlock
            {
                Text = L10n.Get("Transfer_ImportQuestionBody"),
                TextWrapping = TextWrapping.Wrap,
            },
            PrimaryButtonText = L10n.Get("Transfer_Merge"),
            SecondaryButtonText = L10n.Get("Transfer_ReplaceAll"),
            CloseButtonText = L10n.Get("Common_Cancel"),
            DefaultButton = ContentDialogButton.Primary,
        }.Id("import-question");
        var answer = await shell.ShowDialog(question);
        if (shell.IsClosing) return;
        ImportMode? mode = answer switch
        {
            ContentDialogResult.Primary => ImportMode.Merge,
            ContentDialogResult.Secondary => ImportMode.Replace,
            _ => null,
        };
        if (mode is not { } chosen || shell.Model.ImportJson(json, chosen) is not { } summary) return;
        if (shell.IsClosing) return;
        var missing = shell.Model.RestoreAttachments(path)?.Missing ?? 0;
        var note = missing > 0 ? " " + L10n.Format("Transfer_MissingAttachments", Day.Counted(missing, "attached file")) : "";
        await shell.ShowDialog(new ContentDialog
        {
            Title = L10n.Get("Transfer_ImportCompleteTitle"),
            Content = L10n.Format("Transfer_ImportCompleteBody", Day.Counted(summary.Projects, "project"), Day.Counted(summary.Tasks, "task")) + note,
            CloseButtonText = L10n.Get("Common_OK"),
            DefaultButton = ContentDialogButton.Close,
        }.Id("import-complete"));
    }
}
