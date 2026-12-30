using OpenBoard.Core;
using Xunit;

namespace OpenBoard.Core.Tests;

public class ListRenameTests
{
    [Fact]
    public void DoubleClickStartsRenameOnlyOnWorkItemsListTab()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        model.Destination = Destination.Project(model.Projects[0].Id);
        var task = model.Tasks[0];

        model.ProjectTab = ProjectTab.Overview;
        Assert.False(ListRenameSession.TryBegin(model, model.ProjectTab, task));
        Assert.Null(model.RenamingTaskId);

        model.ProjectTab = ProjectTab.WorkItems;
        Assert.False(ListRenameSession.TryBegin(model, model.ProjectTab, task, WorkLayout.Kanban));
        Assert.Null(model.RenamingTaskId);

        Assert.True(ListRenameSession.TryBegin(model, model.ProjectTab, task, WorkLayout.List));
        Assert.Equal(task.Id, model.RenamingTaskId);

        // Starting another row's rename while one is active must not overwrite it.
        var second = model.Tasks[1];
        Assert.False(ListRenameSession.TryBegin(model, model.ProjectTab, second, WorkLayout.List));
        Assert.Equal(task.Id, model.RenamingTaskId);
    }

    [Fact]
    public void EnterSavesTitleOnceAndIgnoresTrailingBlur()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        model.Destination = Destination.Project(model.Projects[0].Id);
        var task = model.Tasks[0];
        ListRenameSession.TryBegin(model, ProjectTab.WorkItems, task);

        var session = new ListRenameSession();
        var (gen, text, restore) = session.AttachEditor(task);
        Assert.Equal(task.Title, text);
        Assert.False(restore);

        Assert.True(session.Commit(gen, model, task, "  Renamed from List  "));
        Assert.Null(model.RenamingTaskId);
        Assert.Equal("Renamed from List", model.Tasks.First(item => item.Id == task.Id).Title);

        // Trailing LostFocus after Enter must not overwrite with stale text.
        Assert.False(session.Commit(gen, model, task, "Stale text", isBlur: true));
        Assert.Equal("Renamed from List", model.Tasks.First(item => item.Id == task.Id).Title);
    }

    [Fact]
    public void StaleEditorBlurCannotOverwriteOrClearANewerRename()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        model.Destination = Destination.Project(model.Projects[0].Id);
        var first = model.Tasks[0];
        var second = model.Tasks[1];

        var session = new ListRenameSession();
        ListRenameSession.TryBegin(model, ProjectTab.WorkItems, first);
        var (gen1, _, _) = session.AttachEditor(first);
        Assert.True(session.Cancel(gen1, model, first.Id));

        ListRenameSession.TryBegin(model, ProjectTab.WorkItems, second);
        var (gen2, _, _) = session.AttachEditor(second);

        // Detached blur from first editor must be ignored.
        Assert.False(session.Commit(gen1, model, first, "Stale first", isBlur: true));
        Assert.False(session.Cancel(gen1, model, first.Id));
        Assert.Equal(second.Id, model.RenamingTaskId);
        Assert.Equal(first.Title, model.Tasks.First(item => item.Id == first.Id).Title);

        // Active editor still commits cleanly.
        Assert.True(session.Commit(gen2, model, second, "Updated second"));
        Assert.Null(model.RenamingTaskId);
        Assert.Equal("Updated second", model.Tasks.First(item => item.Id == second.Id).Title);
    }

    [Fact]
    public void RerenderPreservesDraftSelectionAndSuppressesTeardownBlur()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        model.Destination = Destination.Project(model.Projects[0].Id);
        var task = model.Tasks[0];

        var session = new ListRenameSession();
        ListRenameSession.TryBegin(model, ProjectTab.WorkItems, task);
        var (gen1, _, _) = session.AttachEditor(task);
        session.UpdateDraft(gen1, task.Id, "Work in progress", selectionStart: 4, selectionLength: 2);

        session.BeginRebuild();
        var (gen2, rebuiltText, restoreSelection) = session.AttachEditor(task);
        Assert.NotEqual(gen1, gen2);
        Assert.Equal("Work in progress", rebuiltText);
        Assert.True(restoreSelection);
        Assert.Equal(4, session.SelectionStart);
        Assert.Equal(2, session.SelectionLength);

        // Teardown blur from old or new box during rebuild must not commit.
        Assert.False(session.Commit(gen1, model, task, "Work in progress", isBlur: true));
        Assert.False(session.Commit(gen2, model, task, "Work in progress", isBlur: true));
        session.EndRebuild();

        // Late blur from old generation is still rejected; active generation commits.
        Assert.False(session.Commit(gen1, model, task, "Old draft", isBlur: true));
        Assert.True(session.Commit(gen2, model, task, "Final title", isBlur: true));
        Assert.Null(model.RenamingTaskId);
        Assert.Equal("Final title", model.Tasks.First(item => item.Id == task.Id).Title);
    }

    [Fact]
    public void EscapeCancelsWithoutSavingEvenWhenBlurFollows()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        model.Destination = Destination.Project(model.Projects[0].Id);
        var task = model.Tasks[0];
        var original = task.Title;
        ListRenameSession.TryBegin(model, ProjectTab.WorkItems, task);

        var session = new ListRenameSession();
        var (gen, _, _) = session.AttachEditor(task);
        Assert.True(session.Cancel(gen, model, task.Id));
        Assert.Null(model.RenamingTaskId);
        Assert.False(session.Commit(gen, model, task, "Should not save", isBlur: true));
        Assert.Equal(original, model.Tasks.First(item => item.Id == task.Id).Title);
    }

    [Fact]
    public void BlankDraftKeepsOriginalTitleAndRowDoubleClickStillOpensSheet()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        model.Destination = Destination.Project(model.Projects[0].Id);
        var task = model.Tasks[0];
        var original = task.Title;
        ListRenameSession.TryBegin(model, ProjectTab.WorkItems, task);

        var session = new ListRenameSession();
        var (gen, _, _) = session.AttachEditor(task);
        Assert.True(session.Commit(gen, model, task, "   "));
        Assert.Null(model.RenamingTaskId);
        Assert.Equal(original, model.Tasks.First(item => item.Id == task.Id).Title);

        model.OpenInSheet(task);
        Assert.Equal(task.Id, model.TaskDraft?.EditingTaskId);
    }

    [Fact]
    public void DisappearingRowAndLeavingListClearRenamingStateSoPollingIsNeverBlocked()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        model.Destination = Destination.Project(model.Projects[0].Id);
        var task = model.Tasks[0];

        // Row disappears (filtered out / hidden / archived): ReconcileVisible clears RenamingTaskId.
        var session = new ListRenameSession();
        ListRenameSession.TryBegin(model, ProjectTab.WorkItems, task);
        session.AttachEditor(task);
        Assert.True(session.ReconcileVisible(model, [model.Tasks[1].Id]));
        Assert.Null(model.RenamingTaskId);
        Assert.Null(session.ActiveTaskId);

        // Leaving List after real tab transition (which clears SelectedTaskId & RenamingTaskId) still commits draft.
        model.SelectedTaskId = task.Id;
        ListRenameSession.TryBegin(model, ProjectTab.WorkItems, task);
        var (genTab, _, _) = session.AttachEditor(task);
        session.UpdateDraft(genTab, task.Id, "Saved across tab switch");
        model.ProjectTab = ProjectTab.Overview;
        Assert.Null(model.RenamingTaskId);
        Assert.True(session.LeaveList(model, task));
        Assert.Equal("Saved across tab switch", temp.Store.Tasks(model.Projects[0].Id).First(item => item.Id == task.Id).Title);

        // Leaving List after real project transition (which clears selection & reloads Tasks for other project) still persists draft.
        var projectA = model.Projects[0];
        var projectB = model.Projects[1];
        model.ProjectTab = ProjectTab.WorkItems;
        var taskA = model.Tasks.First(item => item.Id == task.Id);
        model.SelectedTaskId = taskA.Id;
        ListRenameSession.TryBegin(model, ProjectTab.WorkItems, taskA);
        var (genProj, _, _) = session.AttachEditor(taskA);
        session.UpdateDraft(genProj, taskA.Id, "Saved across project switch");
        model.Destination = Destination.Project(projectB.Id);
        Assert.Null(model.RenamingTaskId);
        Assert.True(session.LeaveList(model, taskA));
        Assert.Equal("Saved across project switch", temp.Store.Tasks(projectA.Id).First(item => item.Id == taskA.Id).Title);

        // Leaving List for Home also persists and updates Home's loaded tasks.
        model.Destination = Destination.Project(projectA.Id);
        model.ProjectTab = ProjectTab.WorkItems;
        var taskHome = model.Tasks.First(item => item.Id == task.Id);
        model.SelectedTaskId = taskHome.Id;
        ListRenameSession.TryBegin(model, ProjectTab.WorkItems, taskHome);
        var (genHome, _, _) = session.AttachEditor(taskHome);
        session.UpdateDraft(genHome, taskHome.Id, "Saved across Home switch");
        model.Destination = Destination.Home;
        Assert.True(session.LeaveList(model, taskHome));
        Assert.Equal("Saved across Home switch", model.Tasks.First(item => item.Id == taskHome.Id).Title);
        Assert.Equal("Saved across Home switch", temp.Store.Tasks(projectA.Id).First(item => item.Id == taskHome.Id).Title);
    }

    [Fact]
    public void DeleteKeyAndImeCompositionGuardsPreventUnintendedActions()
    {
        Assert.True(ListRenameSession.ShouldHandleDeleteKey(renamingTaskId: null, sourceIsTextInput: false));
        Assert.False(ListRenameSession.ShouldHandleDeleteKey(renamingTaskId: "t1", sourceIsTextInput: false));
        Assert.False(ListRenameSession.ShouldHandleDeleteKey(renamingTaskId: null, sourceIsTextInput: true));

        Assert.True(CompositionGuard.ShouldSuppressKey(isComposing: true, isEnterOrEscape: true));
        Assert.False(CompositionGuard.ShouldSuppressKey(isComposing: false, isEnterOrEscape: true));
    }
}
