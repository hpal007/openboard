namespace OpenBoard.Core;

/// Generation-tracked inline rename coordinator for work item rows in the List view.
public sealed class ListRenameSession
{
    public long Generation { get; private set; }
    public string? ActiveTaskId { get; private set; }
    public string? Draft { get; private set; }
    public int SelectionStart { get; private set; } = -1;
    public int SelectionLength { get; private set; }
    public bool IsRebuilding { get; private set; }

    public static bool CanStart(ProjectTab tab, WorkLayout layout = WorkLayout.List) =>
        tab == ProjectTab.WorkItems && layout == WorkLayout.List;

    public static bool ShouldHandleDeleteKey(string? renamingTaskId, bool sourceIsTextInput) =>
        renamingTaskId is null && !sourceIsTextInput;

    public static bool TryBegin(AppModel model, ProjectTab tab, TaskItem task, WorkLayout layout = WorkLayout.List)
    {
        if (!CanStart(tab, layout) || model.RenamingTaskId is not null) return false;
        model.RenamingTaskId = task.Id;
        return true;
    }

    /// Attaches a fresh inline editor for <paramref name="task"/> and returns its generation token,
    /// preserving any in-progress draft when the same task's row is rebuilt during a rerender.
    public (long Generation, string Text, bool RestoreSelection) AttachEditor(TaskItem task)
    {
        Generation++;
        var sameTask = ActiveTaskId == task.Id && Draft is not null;
        if (!sameTask)
        {
            ActiveTaskId = task.Id;
            Draft = task.Title;
            SelectionStart = -1;
            SelectionLength = 0;
        }
        return (Generation, Draft!, sameTask && SelectionStart >= 0);
    }

    public void UpdateDraft(long generation, string taskId, string text, int selectionStart = -1, int selectionLength = 0)
    {
        if (generation != Generation || ActiveTaskId != taskId) return;
        Draft = text;
        SelectionStart = selectionStart;
        SelectionLength = selectionLength;
    }

    public void BeginRebuild() => IsRebuilding = true;

    public void EndRebuild() => IsRebuilding = false;

    public bool Commit(long generation, AppModel model, TaskItem task, string draft, bool isBlur = false)
    {
        if (isBlur && IsRebuilding) return false;
        if (generation != Generation || ActiveTaskId != task.Id || model.RenamingTaskId != task.Id) return false;
        Reset();
        model.RenameTask(task, draft);
        return true;
    }

    public bool Cancel(long generation, AppModel model, string taskId)
    {
        if (generation != Generation || ActiveTaskId != taskId || model.RenamingTaskId != taskId) return false;
        Reset();
        model.RenamingTaskId = null;
        return true;
    }

    /// Clears rename state when leaving the List view (tab, project, Home, or layout change),
    /// committing any edited draft even if navigation already cleared RenamingTaskId.
    public bool LeaveList(AppModel model, TaskItem? activeTask)
    {
        if (ActiveTaskId is null && model.RenamingTaskId is null) return false;
        var task = activeTask;
        var draft = Draft;
        var activeId = ActiveTaskId;
        Reset();
        if (task is not null && activeId == task.Id && draft is not null)
        {
            model.RenameTask(task, draft);
            return true;
        }
        if (model.RenamingTaskId is not null)
        {
            model.RenamingTaskId = null;
            return true;
        }
        return false;
    }

    /// Clears RenamingTaskId if the edited row is no longer visible in the List.
    public bool ReconcileVisible(AppModel model, IReadOnlyCollection<string> visibleTaskIds)
    {
        if (model.RenamingTaskId is not { } id)
        {
            if (ActiveTaskId is not null) Reset();
            return false;
        }
        if (visibleTaskIds.Contains(id)) return false;
        Reset();
        model.RenamingTaskId = null;
        return true;
    }

    private void Reset()
    {
        Generation++;
        ActiveTaskId = null;
        Draft = null;
        SelectionStart = -1;
        SelectionLength = 0;
        IsRebuilding = false;
    }
}
