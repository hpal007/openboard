using System.Runtime.CompilerServices;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using OpenBoard.Core;
using Windows.System;

namespace OpenBoard.App;

public sealed class Presenter
{
    private readonly MainWindow shell;
    private ContentDialog? current;
    private string? shownKey;
    private bool isPlainDialogOpen;
    private bool promptUnsaved;
    private TaskSheet.SheetSession? sheetSession;
    private TaskDraft? sheetBaseline;
    private readonly ConditionalWeakTable<ContentDialog, object> preparedDialogs = new();
    public bool IsOpen => current is not null || isPlainDialogOpen;
    private readonly InfoBar errorBar = new() { Severity = InfoBarSeverity.Error, IsClosable = true, MaxWidth = 560 };

    public Presenter(MainWindow shell)
    {
        this.shell = shell;
        errorBar.Id("error-bar");
        errorBar.Title = L10n.Get("Common_ErrorTitle");
        errorBar.HorizontalAlignment = HorizontalAlignment.Center;
        errorBar.VerticalAlignment = VerticalAlignment.Top;
        errorBar.Margin = new Thickness(0, 56, 0, 0);
        errorBar.IsOpen = false;
        errorBar.Closed += (_, _) => errorBar.Visibility = Visibility.Collapsed;
        Grid.SetRowSpan(errorBar, 2);
        Canvas.SetZIndex(errorBar, 100);
        shell.Root.Children.Add(errorBar);
    }

    private AppModel Model => shell.Model;

    private string? WantedKey() => Model.OpenPresentation switch
    {
        Presentation.NewTask => $"task:{Model.TaskDraft?.Id}",
        Presentation.ManageProjects => "manage",
        Presentation.Archive => $"archive:{Model.ArchiveProjectId}",
        Presentation.ProjectSettings => $"settings:{Model.ProjectBeingEdited?.Id}",
        Presentation.ProjectDeletion => $"delete-project:{Model.ProjectPendingDeletion?.Id}",
        Presentation.LaneRename => $"rename-lane:{Model.LaneBeingRenamed?.Id}",
        Presentation.LaneDeletion => $"delete-lane:{Model.LanePendingDeletion?.Id}",
        Presentation.ModuleDeletion => $"delete-module:{Model.ModulePendingDeletion?.Id}",
        Presentation.LabelDeletion => $"delete-label:{Model.LabelPendingDeletion?.Id}",
        Presentation.TaskDeletion => $"delete-task:{Model.TaskPendingDeletion?.Id}",
        Presentation.AddLink => $"add-link:{Model.TaskAddingLink?.Id}",
        Presentation.ModuleEditor => $"module:{Model.ModuleBeingEdited?.Id}",
        Presentation.NewModule => "new-module",
        _ => null,
    };

    public void Sync()
    {
        if (shell.Root.XamlRoot is null || isPlainDialogOpen) return;
        var wanted = WantedKey();
        if (wanted == shownKey) return;
        if (current is not null)
        {
            current.Hide();
            return;
        }
        if (wanted is null) return;
        if (Model.OpenPresentation == Presentation.NewTask && Model.TaskDraft is { } draft && sheetBaseline is null)
            sheetBaseline = draft with { LabelIds = new HashSet<string>(draft.LabelIds) };
        var dialog = Build();
        if (dialog is null) return;
        Show(dialog, wanted);
    }

    private ContentDialog? Build() => Model.OpenPresentation switch
    {
        Presentation.NewTask when Model.TaskDraft is { } draft => TaskSheet.Build(shell, draft, sheetBaseline),
        Presentation.ManageProjects => Dialogs.ManageProjects(shell),
        Presentation.Archive when Model.ArchiveProjectId is { } id => Dialogs.Archive(shell, id),
        Presentation.ProjectSettings when Model.ProjectBeingEdited is { } project => ProjectSettingsDialog.Build(shell, project),
        Presentation.ProjectDeletion when Model.ProjectPendingDeletion is { } project => Dialogs.DeleteProject(shell, project),
        Presentation.LaneRename when Model.LaneBeingRenamed is { } lane => Dialogs.RenameLane(shell, lane),
        Presentation.LaneDeletion when Model.LanePendingDeletion is { } lane => Dialogs.DeleteLane(shell, lane),
        Presentation.ModuleDeletion when Model.ModulePendingDeletion is { } module => Dialogs.DeleteModule(shell, module),
        Presentation.LabelDeletion when Model.LabelPendingDeletion is { } label => Dialogs.DeleteLabel(shell, label),
        Presentation.TaskDeletion when Model.TaskPendingDeletion is { } task => Dialogs.DeleteTask(shell, task),
        Presentation.AddLink when Model.TaskAddingLink is { } task => Dialogs.AddLink(shell, task),
        Presentation.ModuleEditor when Model.ModuleBeingEdited is { } module => Dialogs.ModuleEditor(shell, module, isNew: false),
        Presentation.NewModule when Model.SelectedProject is { } project =>
            Dialogs.ModuleEditor(shell, new Module { ProjectId = project.Id }, isNew: true),
        _ => null,
    };

    private async void Show(ContentDialog dialog, string key)
    {
        Prepare(dialog);
        current = dialog;
        shownKey = key;
        sheetSession = dialog.Tag as TaskSheet.SheetSession;
        promptUnsaved = false;
        using var _ = shell.HideOwnedSecondary();
        try
        {
            await dialog.ShowAsync();
        }
        catch (Exception error) when (error is InvalidOperationException or System.Runtime.InteropServices.COMException)
        {
        }
        current = null;
        if (promptUnsaved && sheetSession is { } session)
        {
            promptUnsaved = false;
            session.Capture();
            var choice = await ShowDialog(UnsavedDialog());
            if (choice == ContentDialogResult.Primary)
            {
                if (session.Save()) ClearModel(key);
            }
            else if (choice == ContentDialogResult.Secondary)
            {
                ClearModel(key);
            }
        }
        else if (WantedKey() == key) ClearModel(key);
        else if (key.StartsWith("task:", StringComparison.Ordinal)) sheetBaseline = null;
        sheetSession = null;
        shownKey = null;
        shell.Invalidate();
    }

    private void ClearModel(string key)
    {
        switch (key.Split(':')[0])
        {
            case "task":
                Model.TaskDraft = null;
                sheetBaseline = null;
                break;
            case "manage": Model.IsManagingProjects = false; break;
            case "archive": Model.ArchiveProjectId = null; break;
            case "settings": Model.ProjectBeingEdited = null; break;
            case "delete-project": Model.ProjectPendingDeletion = null; break;
            case "rename-lane": Model.LaneBeingRenamed = null; break;
            case "delete-lane": Model.LanePendingDeletion = null; break;
            case "delete-module": Model.ModulePendingDeletion = null; break;
            case "delete-label": Model.LabelPendingDeletion = null; break;
            case "delete-task": Model.TaskPendingDeletion = null; break;
            case "add-link": Model.TaskAddingLink = null; break;
            case "module": Model.ModuleBeingEdited = null; break;
            case "new-module": Model.IsCreatingModule = false; break;
        }
    }

    public void ApplyLanguage()
    {
        errorBar.Title = L10n.Get("Common_ErrorTitle");
    }

    public void Prepare(ContentDialog dialog)
    {
        dialog.XamlRoot = shell.Root.XamlRoot;
        dialog.RequestedTheme = shell.Root.ActualTheme;
        dialog.FlowDirection = shell.Root.FlowDirection;
        dialog.Style ??= (Style)Application.Current.Resources["DefaultContentDialogStyle"];
        AttachDismissHandlers(dialog);
    }

    private void AttachDismissHandlers(ContentDialog dialog)
    {
        if (!preparedDialogs.TryAdd(dialog, new object())) return;
        var ownPopups = new HashSet<Popup>();
        bool HasChildPopup() => dialog.XamlRoot is { } xamlRoot
            && VisualTreeHelper.GetOpenPopupsForXamlRoot(xamlRoot).Any(popup => !ownPopups.Contains(popup));

        // Preserve native Escape/Close behavior on plain dialogs; intercept only TaskSheet's unsaved-edit flow.
        if (dialog.Tag is TaskSheet.SheetSession)
        {
            dialog.PreviewKeyDown += (_, e) =>
            {
                if (e.Key != VirtualKey.Escape) return;
                if (HasChildPopup()) return;
                e.Handled = true;
                if (!TryCloseSheet(dialog)) return;
                dialog.Hide();
            };
            dialog.CloseButtonClick += (_, e) =>
            {
                if (!TryCloseSheet(dialog)) e.Cancel = true;
            };
        }

        PointerEventHandler? backdropHandler = null;
        var hookedTargets = new List<UIElement>();
        var clickSession = new OutsideClickSession();
        dialog.Opened += (_, _) =>
        {
            if (backdropHandler is not null || dialog.XamlRoot is not { } root) return;
            var card = FindNamedDescendant(dialog, "BackgroundElement") ?? (FrameworkElement)dialog;
            var popups = VisualTreeHelper.GetOpenPopupsForXamlRoot(root);
            ownPopups.Clear();
            foreach (var popup in popups) ownPopups.Add(popup);
            clickSession.Reset();
            backdropHandler = (_, e) =>
            {
                if (dialog.XamlRoot is null) return;
                // The same click reaches every element hooked below; deduplicate by pointer + timestamp
                // and guard against duplicate dismissals once closing starts.
                var click = e.GetCurrentPoint(null);
                var point = click.Position;
                var origin = card.TransformToVisual(null).TransformPoint(new Windows.Foundation.Point(0, 0));
                if (!clickSession.TryDismiss(
                        click.PointerId,
                        click.Timestamp,
                        shell.Settings.Bool(SettingKey.DismissDialogsOnOutsideClick),
                        HasChildPopup(),
                        point.X - origin.X,
                        point.Y - origin.Y,
                        card.ActualWidth,
                        card.ActualHeight,
                        dialog.Tag as Func<bool>))
                    return;
                if (dialog.Tag is TaskSheet.SheetSession session && !session.IsClean()) promptUnsaved = true;
                e.Handled = true;
                dialog.Hide();
            };
            dialog.AddHandler(UIElement.PointerPressedEvent, backdropHandler, true);
            hookedTargets.Add(dialog);
            foreach (var popup in popups)
            {
                if (popup.Child is { } child && !hookedTargets.Contains(child))
                {
                    child.AddHandler(UIElement.PointerPressedEvent, backdropHandler, true);
                    hookedTargets.Add(child);
                }
            }
            if (root.Content is { } rootContent && !hookedTargets.Contains(rootContent))
            {
                rootContent.AddHandler(UIElement.PointerPressedEvent, backdropHandler, true);
                hookedTargets.Add(rootContent);
            }
        };
        dialog.Closed += (_, _) =>
        {
            ownPopups.Clear();
            clickSession.Reset();
            if (backdropHandler is null) return;
            foreach (var target in hookedTargets)
            {
                target.RemoveHandler(UIElement.PointerPressedEvent, backdropHandler);
            }
            hookedTargets.Clear();
            backdropHandler = null;
        };
    }

    private bool TryCloseSheet(ContentDialog dialog)
    {
        if (dialog.Tag is not TaskSheet.SheetSession session) return true;
        if (session.NotesLinkOpen())
        {
            session.CancelNotesLink();
            return false;
        }
        if (session.NotesEditing())
        {
            session.EndNotes();
            return false;
        }
        if (!session.IsClean())
        {
            promptUnsaved = true;
            dialog.Hide();
            return false;
        }
        return true;
    }

    private static FrameworkElement? FindNamedDescendant(DependencyObject root, string name)
    {
        var count = VisualTreeHelper.GetChildrenCount(root);
        for (var i = 0; i < count; i++)
        {
            var child = VisualTreeHelper.GetChild(root, i);
            if (child is FrameworkElement element && element.Name == name) return element;
            if (FindNamedDescendant(child, name) is { } found) return found;
        }
        return null;
    }

    public async Task<ContentDialogResult> ShowDialog(ContentDialog dialog)
    {
        if (current is not null)
        {
            Model.CloseAll();
            var waiting = current;
            var closed = new TaskCompletionSource();
            waiting.Closed += (_, _) => closed.TrySetResult();
            waiting.Hide();
            await closed.Task;
        }
        Prepare(dialog);
        isPlainDialogOpen = true;
        using var _ = shell.HideOwnedSecondary();
        try
        {
            return await dialog.ShowAsync();
        }
        finally
        {
            isPlainDialogOpen = false;
            shell.Invalidate();
        }
    }

    public async Task Alert(string title, string message)
    {
        var dialog = new ContentDialog
        {
            Title = title,
            Content = new TextBlock { Text = message, TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true },
            CloseButtonText = L10n.Get("Common_OK"),
            DefaultButton = ContentDialogButton.Close,
        };
        await ShowDialog(dialog);
    }

    private static ContentDialog UnsavedDialog() => new ContentDialog
    {
        Title = L10n.Get("Dialog_UnsavedTitle"),
        Content = new TextBlock { Text = L10n.Get("Dialog_UnsavedBody"), TextWrapping = TextWrapping.Wrap },
        PrimaryButtonText = L10n.Get("Common_Save"),
        SecondaryButtonText = L10n.Get("Dialog_Discard"),
        CloseButtonText = L10n.Get("Common_Cancel"),
        DefaultButton = ContentDialogButton.Primary,
    }.Id("unsaved-changes");

    public async Task<bool> Confirm(string title, string message, string confirm, bool destructive)
    {
        var dialog = Dialogs.Confirmation(title, message, confirm, destructive);
        return await ShowDialog(dialog) == ContentDialogResult.Primary;
    }

    public void ShowError(string message)
    {
        errorBar.Message = message;
        errorBar.Visibility = Visibility.Visible;
        errorBar.IsOpen = true;
    }
}
