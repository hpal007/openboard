using System.Runtime.InteropServices;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using OpenBoard.Core;
using Windows.ApplicationModel.DataTransfer;
using Windows.System;

namespace OpenBoard.App;

public static class Dialogs
{
    public static ContentDialog Confirmation(string title, string message, string confirm, bool destructive)
    {
        var dialog = new ContentDialog
        {
            Title = title,
            Content = new TextBlock { Text = message, TextWrapping = TextWrapping.Wrap },
            PrimaryButtonText = confirm,
            CloseButtonText = L10n.Get("Common_Cancel"),
            DefaultButton = destructive ? ContentDialogButton.Close : ContentDialogButton.Primary,
        }.Id("confirmation");
        if (destructive) dialog.PrimaryButtonStyle = DangerButtonStyle();
        return dialog;
    }

    public static Style DangerButtonStyle()
    {
        var style = new Style(typeof(Button)) { BasedOn = (Style)Application.Current.Resources["AccentButtonStyle"] };
        var red = Ui.IsDark ? Ui.Argb(0xFF, 0xE8, 0x5A, 0x4F) : Ui.Argb(0xFF, 0xC4, 0x2B, 0x1C);
        style.Setters.Add(new Setter(Control.BackgroundProperty, Ui.Solid(red)));
        style.Setters.Add(new Setter(Control.ForegroundProperty, Ui.Solid(Microsoft.UI.Colors.White)));
        style.Setters.Add(new Setter(Control.BorderBrushProperty, Ui.Solid(red)));
        return style;
    }

    private static void ConfirmInline(Button anchor, string title, string message, string confirm, Action action)
    {
        var flyout = new Flyout();
        var button = new Button { Content = confirm, Style = DangerButtonStyle(), HorizontalAlignment = HorizontalAlignment.Right }.Id("inline-confirm");
        button.Click += (_, _) =>
        {
            flyout.Hide();
            action();
        };
        flyout.Content = Ui.Column(10,
            Ui.Text(title, 14, FontWeights.SemiBold, null, wrap: true),
            Ui.Text(message, 13, null, Ui.TextSecondary, wrap: true),
            button).Width(260);
        flyout.ShowAt(anchor);
    }


    public static ContentDialog ManageProjects(MainWindow shell)
    {
        var model = shell.Model;
        var dialog = new ContentDialog { Title = L10n.Get("Dialog_ManageProjectsTitle"), CloseButtonText = L10n.Get("Common_Done"), DefaultButton = ContentDialogButton.Close }.Id("manage-projects");
        var list = new StackPanel { Spacing = 4 };
        var scroll = new ScrollViewer { Content = list, Height = 380, Width = 460 };
        var dragSession = new ProjectReorderSession();
        dialog.Closed += (_, _) => dragSession.Close();

        void Render()
        {
            dragSession.Invalidate();
            list.Children.Clear();
            var all = model.AllProjects();
            var active = all.Where(project => !project.Archived).ToList();
            var archived = all.Where(project => project.Archived).ToList();
            list.Children.Add(Ui.Caption(L10n.Get("Dialog_InSidebar")).Margin(4, 0, 0, 4));
            if (active.Count == 0) list.Children.Add(Ui.Text(L10n.Get("Dialog_NoProjects"), 13, null, Ui.TextSecondary).Margin(4));
            for (var index = 0; index < active.Count; index++)
            {
                var project = active[index];
                var position = index;
                var up = Ui.IconButton("", L10n.Get("Dialog_MoveUp"), () => { model.MoveProject(project.Id, position - 1); Render(); }, 12).Id($"manage-up-{project.Key}");
                var down = Ui.IconButton("", L10n.Get("Dialog_MoveDown"), () => { model.MoveProject(project.Id, position + 1); Render(); }, 12).Id($"manage-down-{project.Key}");
                up.IsEnabled = index > 0;
                down.IsEnabled = index < active.Count - 1;
                var archive = Ui.Button(L10n.Get("Parts_Archive"), () => { model.ArchiveProject(project); Render(); }).Id($"manage-archive-{project.Key}");
                var (row, handle) = Row(project, up, down, archive, Delete(project));
                AllowReorder(row, handle, project.Id);
                list.Children.Add(row);
            }
            list.Children.Add(Ui.Caption(L10n.Get("Dialog_Archived")).Margin(4, 12, 0, 4));
            if (archived.Count == 0) list.Children.Add(Ui.Text(L10n.Get("Dialog_ArchivedProjectsHint"), 13, null, Ui.TextSecondary).Margin(4));
            foreach (var project in archived)
            {
                var restore = Ui.Button(L10n.Get("Common_Restore"), () => { model.RestoreProject(project); Render(); }).Id($"manage-restore-{project.Key}");
                var (row, _) = Row(project, restore, Delete(project));
                list.Children.Add(row);
            }
        }

        // Drag from the project's identity area and drop anywhere on another active row to reorder.
        void AllowReorder(FrameworkElement row, FrameworkElement dragHandle, string projectId)
        {
            dragHandle.CanDrag = true;
            row.AllowDrop = true;
            long startedGeneration = 0;
            dragHandle.DragStarting += (_, e) =>
            {
                startedGeneration = dragSession.BeginDrag(projectId);
                if (startedGeneration == 0)
                {
                    e.Cancel = true;
                    return;
                }
                e.Data.SetText(ProjectReorderDrag.Encode(projectId));
                e.Data.RequestedOperation = DataPackageOperation.Move;
            };
            dragHandle.DropCompleted += (_, _) =>
            {
                row.Opacity = 1;
                dragSession.EndDrag(startedGeneration);
            };
            row.DragOver += (_, e) =>
            {
                var accept = dragSession.CanAccept(projectId, e.DataView.Contains(StandardDataFormats.Text));
                e.AcceptedOperation = accept ? DataPackageOperation.Move : DataPackageOperation.None;
                row.Opacity = accept ? 0.6 : 1;
            };
            row.DragLeave += (_, _) => row.Opacity = 1;
            row.Drop += async (_, e) =>
            {
                row.Opacity = 1;
                if (!dragSession.CanAccept(projectId, e.DataView.Contains(StandardDataFormats.Text))) return;
                var (generation, draggingId) = dragSession.CaptureForDrop();
                var deferral = e.GetDeferral();
                try
                {
                    string text;
                    try
                    {
                        text = await e.DataView.GetTextAsync();
                    }
                    catch (Exception error) when (error is COMException or OperationCanceledException or InvalidOperationException)
                    {
                        return;
                    }
                    if (!dragSession.IsCurrent(generation)) return;
                    if (ProjectReorderDrag.TryResolveDrop(model.AllProjects(), draggingId, projectId, text) is not { } resolved) return;
                    model.MoveProject(resolved.SourceId, resolved.TargetIndex);
                    Render();
                }
                finally
                {
                    row.Opacity = 1;
                    dragSession.EndDrag(generation);
                    deferral.Complete();
                }
            };
        }

        Button Delete(Project project)
        {
            Button? button = null;
            button = Ui.IconButton("", L10n.Get("Common_DeleteEllipsis"), () => ConfirmInline(button!, L10n.Format("Dialog_DeleteProjectTitle", project.Name),
                L10n.Get("Dialog_DeleteProjectMessage"), L10n.Get("Dialog_DeleteProjectConfirm"), () =>
                {
                    model.DeleteProject(project);
                    Render();
                }), 12).Id($"manage-delete-{project.Key}");
            return button;
        }

        static (FrameworkElement Row, FrameworkElement DragHandle) Row(Project project, params UIElement[] actions)
        {
            var buttons = Ui.Row(6, actions);
            buttons.VerticalAlignment = VerticalAlignment.Center;
            var identity = Ui.Columns("auto,*",
                Parts.ProjectIcon(project, 22).Margin(0, 0, 12, 0),
                Ui.Column(0, Ui.Text(project.Name, 14), Ui.Text(L10n.Ltr(project.Key), 12, null, Ui.TextSecondary)));
            identity.Background = Ui.Transparent;
            var row = Ui.Card(Ui.Columns("*,auto", identity, buttons), 10, 6).Id($"manage-row-{project.Key}", project.Name);
            return (row, identity);
        }

        Render();
        dialog.Content = Ui.Column(10, scroll, Ui.Caption(L10n.Get("Dialog_ReorderProjectsHint")));
        return dialog;
    }

    public static ContentDialog DeleteProject(MainWindow shell, Project project)
    {
        var dialog = Confirmation(L10n.Format("Dialog_DeleteProjectTitle", project.Name), L10n.Get("Dialog_DeleteProjectMessage"), L10n.Get("Dialog_DeleteProjectConfirm"), true);
        dialog.PrimaryButtonClick += (_, _) => shell.Model.DeleteProject(project);
        return dialog;
    }


    public static ContentDialog Archive(MainWindow shell, string projectId)
    {
        var model = shell.Model;
        var project = model.ProjectWithId(projectId);
        var dialog = new ContentDialog
        {
            Title = Ui.Row(8, Parts.ProjectIcon(project, 20), Ui.Text(L10n.Format("Dialog_ArchivedInTitle", project?.Name ?? ""), 20, FontWeights.SemiBold)),
            CloseButtonText = L10n.Get("Common_Done"),
            DefaultButton = ContentDialogButton.Close,
        }.Id("archived-items");
        dialog.Resources["ContentDialogMaxWidth"] = 640.0;
        var host = new ContentControl { HorizontalContentAlignment = HorizontalAlignment.Stretch, Width = 540, Height = 340 };

        void Render()
        {
            var tasks = model.ArchivedTasks(projectId);
            if (tasks.Count == 0)
            {
                host.Content = Ui.Unavailable("", L10n.Get("Dialog_NothingArchivedTitle"), L10n.Get("Dialog_NothingArchivedMessage"));
                return;
            }
            var list = new StackPanel { Spacing = 4 };
            foreach (var task in tasks)
            {
                var restore = Ui.Button(L10n.Get("Common_Restore"), () => { model.RestoreTask(task); Render(); }).Id($"archived-restore-{model.Identifier(task)}");
                Button? delete = null;
                delete = Ui.IconButton("", L10n.Get("Dialog_DeleteForGoodTip"), () => ConfirmInline(delete!, L10n.Format("Dialog_DeleteTaskTitle", task.Title), L10n.Get("Dialog_CannotUndo"), L10n.Get("Dialog_DeleteTaskConfirm"), () =>
                {
                    model.DeleteTask(task);
                    Render();
                }), 12).Id($"archived-delete-{model.Identifier(task)}");
                var buttons = Ui.Row(6, restore, delete);
                var when = task.ArchivedAt is { } at ? Ui.Caption(Day.Relative(at)).Margin(8, 0, 8, 0) : null;
                list.Children.Add(Ui.Card(Ui.Columns("auto,auto,*,auto,auto",
                    Parts.KindIcon(task.Kind, 14).Margin(0, 0, 10, 0),
                    Ui.Text(L10n.Ltr(model.Identifier(task)), 12, FontWeights.Medium, Ui.TextSecondary).Width(64),
                    Ui.Text(task.Title, 14),
                    when,
                    buttons), 10, 6).Id($"archived-row-{model.Identifier(task)}", task.Title));
            }
            host.Content = new ScrollViewer { Content = list };
        }

        Render();
        dialog.Content = Ui.Column(10, host, Ui.Caption(L10n.Get("Dialog_ArchiveAgentsHint")));
        return dialog;
    }


    public static ContentDialog RenameLane(MainWindow shell, Lane lane)
    {
        var name = new TextBox { Header = L10n.Get("Common_Name"), Text = lane.Name }.Id("rename-lane-name");
        var dialog = new ContentDialog
        {
            Title = L10n.Get("Dialog_RenameLaneTitle"),
            Content = name,
            PrimaryButtonText = L10n.Get("Common_Rename"),
            CloseButtonText = L10n.Get("Common_Cancel"),
            DefaultButton = ContentDialogButton.Primary,
        }.Id("rename-lane");
        name.Loaded += (_, _) =>
        {
            name.Focus(FocusState.Programmatic);
            name.SelectAll();
        };
        name.TextChanged += (_, _) => dialog.IsPrimaryButtonEnabled = name.Text.Trim().Length > 0;
        dialog.PrimaryButtonClick += (_, _) => shell.Model.RenameLane(lane, name.Text);
        return dialog;
    }

    public static ContentDialog DeleteModule(MainWindow shell, Module module)
    {
        var dialog = Confirmation(L10n.Format("Dialog_DeleteModuleTitle", module.Name), L10n.Get("Dialog_DeleteModuleBody"), L10n.Get("Dialog_DeleteModuleButton"), true);
        dialog.PrimaryButtonClick += (_, _) => shell.Model.DeleteModule(module);
        return dialog;
    }

    public static ContentDialog DeleteLane(MainWindow shell, Lane lane)
    {
        var receiving = shell.Model.LaneReceivingTasks(lane)?.Name ?? "";
        var dialog = Confirmation(L10n.Format("Dialog_DeleteLaneTitle", lane.Name), L10n.Format("Dialog_DeleteLaneMessage", receiving), L10n.Get("Dialog_DeleteLaneConfirm"), true);
        dialog.PrimaryButtonClick += (_, _) => shell.Model.DeleteLane(lane);
        return dialog;
    }

    public static ContentDialog DeleteLabel(MainWindow shell, TaskLabel label)
    {
        var dialog = Confirmation($"Delete the “{label.Name}” label?", "It’s removed from every task that has it. The tasks stay. You can’t undo this.", "Delete Label", true);
        dialog.PrimaryButtonClick += (_, _) => shell.Model.DeleteLabel(label);
        return dialog;
    }

    public static ContentDialog DeleteTask(MainWindow shell, TaskItem task)
    {
        var dialog = Confirmation(L10n.Format("Dialog_DeleteTaskTitle", task.Title), L10n.Get("Dialog_DeleteTaskMessage"), L10n.Get("Dialog_DeleteTaskConfirm"), true);
        dialog.PrimaryButtonClick += (_, _) => shell.Model.DeleteTask(task);
        return dialog;
    }


    public static ContentDialog ModuleEditor(MainWindow shell, Module module, bool isNew)
    {
        var name = new TextBox { Header = L10n.Get("Common_Name"), PlaceholderText = L10n.Get("Dialog_ModuleNamePlaceholder"), Text = module.Name }.Id("module-name");
        var description = new TextBox
        {
            Header = L10n.Get("Common_Description"),
            PlaceholderText = L10n.Get("Dialog_ModuleDescPlaceholder"),
            Text = module.Description,
            AcceptsReturn = true,
            TextWrapping = TextWrapping.Wrap,
            MinHeight = 80,
            MaxHeight = 140,
        }.Id("module-description");
        var dialog = new ContentDialog
        {
            Title = L10n.Get(isNew ? "Dialog_NewModuleTitle" : "Dialog_EditModuleTitle"),
            Content = Ui.Column(12, name, description).Width(380),
            PrimaryButtonText = L10n.Get(isNew ? "Common_Create" : "Common_Save"),
            CloseButtonText = L10n.Get("Common_Cancel"),
            DefaultButton = ContentDialogButton.Primary,
        }.Id("module-editor");
        void Update() => dialog.IsPrimaryButtonEnabled = name.Text.Trim().Length > 0;
        name.TextChanged += (_, _) => Update();
        name.Loaded += (_, _) => name.Focus(FocusState.Programmatic);
        Update();
        dialog.PrimaryButtonClick += (_, e) =>
        {
            if (!shell.Model.SaveModule(module with { Name = name.Text.Trim(), Description = description.Text }, isNew)) e.Cancel = true;
        };
        return dialog;
    }

    public static ContentDialog AddLink(MainWindow shell, TaskItem task)
    {
        var model = shell.Model;
        var kindBox = new ComboBox { HorizontalAlignment = HorizontalAlignment.Stretch };
        kindBox.Items.Add(new ComboBoxItem { Content = L10n.Get("Dialog_LinkKindBlocks"), Tag = LinkKind.Blocks });
        kindBox.Items.Add(new ComboBoxItem { Content = L10n.Get("Dialog_LinkKindRelates"), Tag = LinkKind.Relates });
        kindBox.Items.Add(new ComboBoxItem { Content = L10n.Get("Dialog_LinkKindEvidence"), Tag = LinkKind.Evidence });
        kindBox.SelectedIndex = 0;

        var candidates = model.Projects
            .SelectMany(p => model.TasksFor(p.Id))
            .Where(t => t.Id != task.Id)
            .ToList();
        var taskBox = new ComboBox { HorizontalAlignment = HorizontalAlignment.Stretch, PlaceholderText = L10n.Get("Dialog_ChooseWorkItem") };
        foreach (var candidate in candidates)
        {
            taskBox.Items.Add(new ComboBoxItem { Content = $"{L10n.Ltr(model.Identifier(candidate))} — {candidate.Title}", Tag = candidate.Id });
        }
        if (taskBox.Items.Count > 0) taskBox.SelectedIndex = 0;

        var refBox = new TextBox { PlaceholderText = L10n.Get("Dialog_EvidencePlaceholder"), FlowDirection = FlowDirection.LeftToRight, Visibility = Visibility.Collapsed };
        var dialog = new ContentDialog
        {
            Title = L10n.Format("Dialog_AddLinkTitle", L10n.Ltr(model.Identifier(task))),
            PrimaryButtonText = L10n.Get("Common_Add"),
            CloseButtonText = L10n.Get("Common_Cancel"),
            DefaultButton = ContentDialogButton.Primary,
            Content = Ui.Column(10, kindBox, taskBox, refBox).Width(380),
        }.Id("add-link-dialog");

        LinkKind CurrentKind() => kindBox.SelectedItem is ComboBoxItem { Tag: LinkKind k } ? k : LinkKind.Blocks;
        void UpdateValidity()
        {
            var kind = CurrentKind();
            var isEvidence = kind == LinkKind.Evidence;
            taskBox.Visibility = isEvidence ? Visibility.Collapsed : Visibility.Visible;
            refBox.Visibility = isEvidence ? Visibility.Visible : Visibility.Collapsed;
            dialog.IsPrimaryButtonEnabled = isEvidence
                ? refBox.Text.Trim().Length > 0
                : taskBox.SelectedItem is ComboBoxItem { Tag: string };
        }
        kindBox.SelectionChanged += (_, _) => UpdateValidity();
        taskBox.SelectionChanged += (_, _) => UpdateValidity();
        refBox.TextChanged += (_, _) => UpdateValidity();
        UpdateValidity();

        dialog.PrimaryButtonClick += (_, args) =>
        {
            var kind = CurrentKind();
            var ok = kind == LinkKind.Evidence
                ? model.CreateItemLink(task.Id, kind, null, refBox.Text.Trim())
                : taskBox.SelectedItem is ComboBoxItem { Tag: string targetId } && model.CreateItemLink(task.Id, kind, targetId, null);
            if (!ok) args.Cancel = true;
            else model.TaskAddingLink = null;
        };
        return dialog;
    }
}
