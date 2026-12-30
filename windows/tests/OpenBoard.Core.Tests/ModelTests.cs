using OpenBoard.Core;
using Xunit;

namespace OpenBoard.Core.Tests;

public class ModelTests
{
    [Fact]
    public void HeldDragCancelsWithoutWritingWhenProjectChanges()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        var (web, other) = (model.Projects[0], model.Projects[1]);
        model.Destination = Destination.Project(web.Id);
        var targetLane = model.Lanes.First(item => model.TasksIn(item).Count >= 2);
        var task = model.Tasks.First(item => item.LaneId != targetLane.Id);
        var originalLaneId = task.LaneId;

        var session = new BoardDragSession
        {
            Task = task,
            TargetLaneId = targetLane.Id,
            Slot = 1,
            Lifted = true,
        };

        // Project switches before release (Landing == false): drag must cancel without writing.
        model.Destination = Destination.Project(other.Id);
        session.LeaveProject();
        session.Finish();

        Assert.Null(model.ErrorMessage);
        Assert.False(session.Committed);
        Assert.All(model.Tasks, item => Assert.Equal(other.Id, item.ProjectId));
        Assert.Equal(originalLaneId, temp.Store.Tasks(web.Id).First(item => item.Id == task.Id).LaneId);
    }

    [Fact]
    public void ReleasedPriorityModuleAndLabelDropsPersistAcrossImmediateProjectSwitch()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        var (web, other) = (model.Projects[0], model.Projects[1]);
        model.Destination = Destination.Project(web.Id);
        var targetLane = model.Lanes.First(item => item.Status == TaskStatus.Todo);
        var sourceLane = model.Lanes.First(item => item.Id != targetLane.Id && item.Status != TaskStatus.Done);

        // 1. Priority drop + immediate project switch persists BOTH priority and lane/slot.
        var prioTask = temp.Store.CreateTask(sourceLane.Id, "Drag Prio", false);
        temp.Store.UpdateTask(prioTask with { Priority = Priority.Low });
        model.Reload();
        var freshPrio = model.Tasks.First(item => item.Id == prioTask.Id);
        var urgentCell = model.TasksIn(targetLane).Where(item => item.Priority == Priority.Urgent).Select(item => item.Id).ToList();
        var prioSession = new BoardDragSession
        {
            Task = freshPrio,
            TargetLaneId = targetLane.Id,
            TargetSwimlane = new BoardSwimlaneTarget(SwimlaneGroup.Priority, "urgent", Priority.Urgent),
            TargetCellIds = urgentCell,
            Slot = 0,
            Lifted = true,
        };
        Assert.True(prioSession.Land(model, model.Settings, hasLaneView: true));
        Assert.False(prioSession.Land(model, model.Settings, hasLaneView: true)); // duplicate Land is a no-op
        model.Destination = Destination.Project(other.Id);
        prioSession.LeaveProject();
        prioSession.Finish();

        var savedPrio = temp.Store.Tasks(web.Id).First(item => item.Id == prioTask.Id);
        Assert.Equal(targetLane.Id, savedPrio.LaneId);
        Assert.Equal(Priority.Urgent, savedPrio.Priority);
        Assert.All(model.Tasks, item => Assert.Equal(other.Id, item.ProjectId));

        // 2. Module drop + immediate project switch persists BOTH module and lane.
        model.Destination = Destination.Project(web.Id);
        var module = model.Modules.First();
        var modTask = temp.Store.CreateTask(sourceLane.Id, "Drag Mod", false);
        model.Reload();
        var freshMod = model.Tasks.First(item => item.Id == modTask.Id);
        var modSession = new BoardDragSession
        {
            Task = freshMod,
            TargetLaneId = targetLane.Id,
            TargetSwimlane = new BoardSwimlaneTarget(SwimlaneGroup.Module, module.Id, null),
            TargetCellIds = model.TasksIn(targetLane).Where(item => item.ModuleId == module.Id).Select(item => item.Id).ToList(),
            Slot = 0,
            Lifted = true,
        };
        Assert.True(modSession.Land(model, model.Settings, hasLaneView: true));
        model.Destination = Destination.Project(other.Id);
        modSession.LeaveProject();

        var savedMod = temp.Store.Tasks(web.Id).First(item => item.Id == modTask.Id);
        Assert.Equal(targetLane.Id, savedMod.LaneId);
        Assert.Equal(module.Id, savedMod.ModuleId);

        // 3. Multi-label drop preserves unrelated labels and persists across project switch.
        model.Destination = Destination.Project(web.Id);
        var labelA = model.Labels[0];
        var labelB = model.Labels[1];
        var labelC = model.Labels.Count > 2 ? model.Labels[2] : temp.Store.CreateLabel(web.Id, "Extra", "blue");
        var lblTask = temp.Store.CreateTask(sourceLane.Id, "Drag Label", false);
        temp.Store.SetTaskLabels(lblTask.Id, [labelA.Id, labelC.Id]);
        model.Reload();
        var freshLbl = model.Tasks.First(item => item.Id == lblTask.Id);
        var lblSession = new BoardDragSession
        {
            Task = freshLbl,
            TargetLaneId = targetLane.Id,
            SourceSwimlane = new BoardSwimlaneTarget(SwimlaneGroup.Label, labelA.Id, null),
            TargetSwimlane = new BoardSwimlaneTarget(SwimlaneGroup.Label, labelB.Id, null),
            TargetCellIds = model.TasksIn(targetLane).Where(item => item.LabelIds.Contains(labelB.Id)).Select(item => item.Id).ToList(),
            Slot = 0,
            Lifted = true,
        };
        Assert.True(lblSession.Land(model, model.Settings, hasLaneView: true));
        model.Destination = Destination.Project(other.Id);
        lblSession.LeaveProject();

        var savedLbl = temp.Store.Tasks(web.Id).First(item => item.Id == lblTask.Id);
        Assert.Equal(targetLane.Id, savedLbl.LaneId);
        Assert.DoesNotContain(labelA.Id, savedLbl.LabelIds);
        Assert.Contains(labelB.Id, savedLbl.LabelIds);
        Assert.Contains(labelC.Id, savedLbl.LabelIds);
    }

    [Fact]
    public void NormalAndSwimlaneSessionDropsPreserveOrderingCollapsedDoneAndUnchangedNoOp()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        model.Destination = Destination.Project(model.Projects[0].Id);
        var targetLane = model.Lanes.First(item => model.TasksIn(item).Count >= 2);
        var existing = model.TasksIn(targetLane)[0];

        var unchanged = new BoardDragSession
        {
            Task = existing,
            TargetLaneId = targetLane.Id,
            Slot = 0,
            Lifted = true,
        };
        Assert.True(unchanged.Land(model, model.Settings, hasLaneView: true));
        Assert.False(unchanged.Committed);

        var moved = model.Tasks.First(item => item.LaneId != targetLane.Id);
        var session = new BoardDragSession
        {
            Task = moved,
            TargetLaneId = targetLane.Id,
            Slot = 1,
            Lifted = true,
        };
        Assert.True(session.Land(model, model.Settings, hasLaneView: true));
        Assert.True(session.Committed);
        session.Finish();
        Assert.Equal(moved.Id, model.TasksIn(targetLane)[1].Id);

        // Collapsed Done target preserves top-of-lane insertion on cross-lane drop.
        var doneLane = model.Lanes.First(item => item.Status == TaskStatus.Done);
        var freshMoved = model.Tasks.First(item => item.Id == moved.Id);
        var collapsedSession = new BoardDragSession
        {
            Task = freshMoved,
            TargetLaneId = doneLane.Id,
            TargetSwimlane = new BoardSwimlaneTarget(SwimlaneGroup.Priority, "high", Priority.High),
            DroppedOnCollapsed = true,
            Slot = 0,
            Lifted = true,
        };
        Assert.True(collapsedSession.Land(model, model.Settings, hasLaneView: true));
        Assert.Equal(moved.Id, model.TasksIn(doneLane)[0].Id);
    }

    [Theory]
    [InlineData("a", 1, 3)]
    [InlineData("b", 0, 1)]
    [InlineData("a", 0, 1)]
    [InlineData("x", 1, 2)]
    [InlineData("new", 2, 4)]
    [InlineData("new", 99, 4)]
    [InlineData("a", -1, 1)]
    [InlineData("x", -1, 1)]
    public void SwimlaneSlotsRespectOtherRows(string id, int slot, int expected)
    {
        Assert.Equal(expected, AppModel.SwimlaneIndex(["first", "a", "x", "b", "last"], ["a", "b"], id, slot));
    }

    [Fact]
    public void SwimlaneIndexHandlesEmptyMovingOnlyAndFilteredCells()
    {
        // Empty cell in the same lane keeps original index; cross-lane appends to the end.
        Assert.Equal(1, AppModel.SwimlaneIndex(["first", "a", "last"], [], "a", 0));
        Assert.Equal(3, AppModel.SwimlaneIndex(["first", "a", "last"], [], "new", 0));

        // Moving-only cell stays at its original index even with oversized slot.
        Assert.Equal(1, AppModel.SwimlaneIndex(["first", "a", "last"], ["a"], "a", 0));
        Assert.Equal(1, AppModel.SwimlaneIndex(["first", "a", "last"], ["a"], "a", 5));

        // Filtered-out tasks (e.g. Done tasks outside DoneWindow) stay undisturbed when anchoring to visible cards.
        Assert.Equal(3, AppModel.SwimlaneIndex(["old-done", "a", "hidden-done", "b"], ["a", "b"], "new", 1));
        Assert.Equal(4, AppModel.SwimlaneIndex(["old-done", "a", "hidden-done", "b"], ["a", "b"], "new", 2));
    }

    [Fact]
    public void MoveTaskInSwimlanePersistsOrderAndAbortsWhenReassignmentFails()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        var project = model.Projects[0];
        model.Destination = Destination.Project(project.Id);

        var lane = model.Lanes.First(item => item.Status == TaskStatus.Todo);
        var t1 = temp.Store.CreateTask(lane.Id, "Swim A", false);
        var t2 = temp.Store.CreateTask(lane.Id, "Swim B", false);
        var t3 = temp.Store.CreateTask(lane.Id, "Swim C", false);
        temp.Store.UpdateTask(t1 with { Priority = Priority.High });
        temp.Store.UpdateTask(t2 with { Priority = Priority.Low });
        temp.Store.UpdateTask(t3 with { Priority = Priority.High });
        model.Reload();

        var fresh1 = model.Tasks.First(item => item.Id == t1.Id);
        var fresh3 = model.Tasks.First(item => item.Id == t3.Id);
        var highCell = model.TasksIn(lane).Where(item => item.Priority == Priority.High).Select(item => item.Id).ToList();
        var highCount = highCell.Count;

        // Reorder within the High priority row in the same lane and verify persistence after reload.
        var ok = model.MoveTaskInSwimlane(fresh1, lane, highCell, highCount - 1, SwimlaneGroup.Priority, Priority.High, null, null);
        Assert.True(ok);
        model.Reload();
        var afterHigh = model.TasksIn(lane).Where(item => item.Priority == Priority.High).Select(item => item.Id).ToList();
        Assert.True(afterHigh.IndexOf(t1.Id) > afterHigh.IndexOf(t3.Id));

        // Overlapping labels: moving a multi-label task from one label row to another drops only the source label.
        var labelA = model.Labels[0];
        var labelB = model.Labels[1];
        temp.Store.SetTaskLabels(t1.Id, [labelA.Id, labelB.Id]);
        model.Reload();
        var multi = model.Tasks.First(item => item.Id == t1.Id);
        var labelBCell = model.TasksIn(lane).Where(item => item.LabelIds.Contains(labelB.Id)).Select(item => item.Id).ToList();
        Assert.True(model.MoveTaskInSwimlane(multi, lane, labelBCell, 0, SwimlaneGroup.Label, null, labelA.Id, labelB.Id));
        var updatedMulti = temp.Store.Tasks(project.Id).First(item => item.Id == t1.Id);
        Assert.DoesNotContain(labelA.Id, updatedMulti.LabelIds);
        Assert.Contains(labelB.Id, updatedMulti.LabelIds);

        // Collapsed Done target moves cross-lane task to top of Done lane (index 0).
        var doneLane = model.Lanes.First(item => item.Status == TaskStatus.Done);
        var collapsedOk = model.MoveTaskInSwimlane(fresh3, doneLane, [], 0, SwimlaneGroup.Priority, Priority.High, null, null, collapsedTarget: true);
        Assert.True(collapsedOk);
        Assert.Equal(t3.Id, model.TasksIn(doneLane)[0].Id);

        // Failed reassignment (invalid module ID) must abort before moving the task.
        var fresh2 = model.Tasks.First(item => item.Id == t2.Id);
        var otherLane = model.Lanes.First(item => item.Id != lane.Id && item.Status != TaskStatus.Done);
        var failed = model.MoveTaskInSwimlane(fresh2, otherLane, [], 0, SwimlaneGroup.Module, null, null, "nonexistent-module-id");
        Assert.False(failed);
        Assert.Equal(lane.Id, temp.Store.Tasks(project.Id).First(item => item.Id == t2.Id).LaneId);

        // Failed lane move after reassignment must roll back the grouping field and reload cleanly.
        var bogusLane = new Lane { Id = "missing-lane", ProjectId = project.Id, Name = "Missing", Status = TaskStatus.Doing };
        var moveFailed = model.MoveTaskInSwimlane(fresh2, bogusLane, [], 0, SwimlaneGroup.Priority, Priority.Urgent, null, null);
        Assert.False(moveFailed);
        Assert.Equal(Priority.Low, temp.Store.Tasks(project.Id).First(item => item.Id == t2.Id).Priority);
        Assert.Equal(lane.Id, temp.Store.Tasks(project.Id).First(item => item.Id == t2.Id).LaneId);
    }

    [Fact]
    public void AddsSubtasksOnlyWhenTheirParentExists()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        var parent = model.Tasks.First();
        model.Open(parent);
        Assert.True(model.AddSubtask(parent, "  Write copy  "));
        var child = Assert.Single(model.SubtasksOf(parent));
        Assert.Equal("Write copy", child.Title);
        Assert.Equal(parent.Id, model.ParentOf(child)?.Id);
        Assert.Equal((0, 1), model.SubtaskProgress(parent));
        model.MoveTask(child.Id, model.Lanes.First(lane => lane.Status == TaskStatus.Done), 0);
        Assert.Equal((1, 1), model.SubtaskProgress(parent));
        Assert.Equal((0, 0), model.SubtaskProgress(child));
        // A parent changed in the panel, not by a reload, counts at once.
        var second = model.Tasks.First(item => item.Id != parent.Id && item.Id != child.Id && item.Status != TaskStatus.Done);
        model.Save(second with { ParentId = parent.Id }, second);
        Assert.Equal((1, 2), model.SubtaskProgress(parent));
        var linked = model.Tasks.First(item => item.Id == second.Id);
        model.Save(linked with { ParentId = null }, linked);
        Assert.Equal((1, 1), model.SubtaskProgress(parent));

        model.ArchiveTask(parent);
        Assert.Equal(parent.Id, model.ParentOf(model.Tasks.First(item => item.Id == child.Id))?.Id);
        model.RestoreTask(parent);
        var count = temp.Store.Tasks(parent.ProjectId).Count;
        Assert.False(model.AddSubtask(parent with { Id = "missing" }, "Orphan"));
        Assert.Equal(count, temp.Store.Tasks(parent.ProjectId).Count);
    }

    [Fact]
    public void ArchivedModuleKeepsItsTasksAndRestoresItsPin()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        var task = model.Tasks.First(item => item.ModuleId is not null);
        model.Open(task);
        var module = model.ModuleOf(task)!;
        if (!model.IsPinned(PinKind.Module, module.Id, module.ProjectId)) model.PinItem(PinKind.Module, module.Id);
        model.ModuleFilter = module.Id;
        model.SetModuleArchived(module, true);
        Assert.Null(model.ModuleFilter);
        Assert.True(model.Modules.Single(m => m.Id == module.Id).Archived);
        Assert.Equal(module.Id, model.Tasks.Single(t => t.Id == task.Id).ModuleId);
        Assert.DoesNotContain(model.PinnedItems(module.ProjectId), p => p.Pin.ItemId == module.Id);
        model.SetModuleArchived(module, false);
        Assert.Contains(model.PinnedItems(module.ProjectId), p => p.Pin.ItemId == module.Id);
    }

    [Fact]
    public void OpensTheLastProjectOnLaunch()
    {
        using var temp = new TempStore(seeded: true);
        var settings = AppSettings.InMemory();
        var read = temp.Store.Projects(false)[1];
        settings.Set(SettingKey.LastProjectId, read.Id);
        Assert.Equal(read.Id, temp.Model(settings).Destination.ProjectId);
        settings.Set(SettingKey.LaunchPage, LaunchPage.Home);
        Assert.True(temp.Model(settings).Destination.IsHome);
    }

    [Fact]
    public void HomeLoadsEveryProjectsTasks()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        model.Destination = Destination.Home;
        Assert.Equal(18, model.Tasks.Count);
        Assert.Empty(model.Lanes);
    }

    [Fact]
    public void OnlyOnePresentationIsOpen()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        model.IsSearching = true;
        model.BeginNewTask();
        Assert.False(model.IsSearching);
        Assert.NotNull(model.TaskDraft);
        model.IsManagingProjects = true;
        Assert.Null(model.TaskDraft);
        Assert.Equal(Presentation.ManageProjects, model.OpenPresentation);
        model.CloseAll();
        Assert.Null(model.OpenPresentation);
    }

    [Fact]
    public void FiltersNarrowTheBoard()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        var web = model.Projects[0];
        model.Destination = Destination.Project(web.Id);
        var todo = model.BoardLanes.First(lane => lane.Status == TaskStatus.Todo);
        Assert.Equal(3, model.VisibleTasks(todo).Count);
        model.PriorityFilter = new() { Priority.Urgent };
        Assert.Single(model.VisibleTasks(todo));
        Assert.True(model.HasActiveFilters);
        model.ClearFilters();
        model.KindFilter = new() { TaskKind.Improvement };
        Assert.Equal("Compress hero images", model.VisibleTasks(todo).Single().Title);
        var bug = model.Labels.First(label => label.Name == "Bug");
        model.ShowWorkItems(label: bug);
        Assert.Single(model.VisibleTasks(todo));
        model.Destination = Destination.Home;
        Assert.False(model.HasActiveFilters);
    }

    [Fact]
    public void CreatesAndEditsWorkItemsFromDrafts()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        model.Destination = Destination.Project(model.Projects[0].Id);
        model.BeginNewTask();
        var draft = model.TaskDraft!;
        Assert.Equal(TaskStatus.Todo, model.Lanes.First(lane => lane.Id == draft.LaneId).Status);
        draft.Title = "Add a sitemap";
        draft.Priority = Priority.High;
        draft.LabelIds = new() { model.Labels[0].Id };
        Assert.True(model.Create(draft));
        var task = model.Tasks.Single(item => item.Title == "Add a sitemap");
        Assert.Equal(Priority.High, task.Priority);
        Assert.Single(task.LabelIds);

        var edit = TaskDraft.Editing(task);
        edit.Title = "  Add a sitemap.xml ";
        edit.LaneId = model.BoardLanes.First(lane => lane.Status == TaskStatus.Done).Id;
        Assert.True(model.Apply(edit));
        task = model.Tasks.Single(item => item.Id == task.Id);
        Assert.Equal("Add a sitemap.xml", task.Title);
        Assert.Equal(TaskStatus.Done, task.Status);
        edit.Title = " ";
        Assert.False(model.Apply(edit));
    }

    [Fact]
    public void LaneTaskRoutingOpensInlineOrFullSheetWithContext()
    {
        using var temp = new TempStore(seeded: true);
        var settings = AppSettings.InMemory();
        var model = temp.Model(settings);
        var web = model.Projects[0];
        model.Destination = Destination.Project(web.Id);
        var backlog = model.Lanes.First(lane => lane.Status == TaskStatus.Backlog);
        var todo = model.Lanes.First(lane => lane.Status == TaskStatus.Todo);
        var review = model.Lanes.First(lane => lane.Name == "Review");
        var done = model.Lanes.First(lane => lane.Status == TaskStatus.Done);
        var launch = model.Modules.First(module => module.Name == "Launch");

        model.BeginTaskFromLane(todo, openDetails: false);
        Assert.Equal(todo.Id, model.AddingTaskInLaneId);
        Assert.Null(model.TaskDraft);

        model.ModuleFilter = launch.Id;
        model.PriorityFilter = new() { Priority.Urgent };
        model.LabelFilter = new() { model.Labels[0].Id };
        model.BeginTaskFromLane(review, openDetails: true);
        Assert.Null(model.AddingTaskInLaneId);
        var firstDraft = model.TaskDraft!;
        Assert.Equal(web.Id, firstDraft.ProjectId);
        Assert.Equal(review.Id, firstDraft.LaneId);
        Assert.Equal(launch.Id, firstDraft.ModuleId);
        Assert.Equal(Priority.Urgent, firstDraft.Priority);
        Assert.Equal(new[] { model.Labels[0].Id }, firstDraft.LabelIds);
        Assert.Equal(TaskKind.Task, firstDraft.Kind);

        model.BeginTaskFromLane(review, openDetails: true);
        Assert.Same(firstDraft, model.TaskDraft);

        var countBeforeCancel = model.Tasks.Count;
        model.TaskDraft = null;
        Assert.Equal(countBeforeCancel, model.Tasks.Count);

        model.ModuleFilter = "missing-module-id";
        model.BeginTaskFromLane(backlog, openDetails: true);
        Assert.Equal(backlog.Id, model.TaskDraft!.LaneId);
        Assert.Null(model.TaskDraft.ModuleId);

        model.ModuleFilter = null;
        model.BeginTaskFromLane(done, openDetails: true);
        var doneDraft = model.TaskDraft!;
        Assert.Equal(done.Id, doneDraft.LaneId);
        Assert.Null(doneDraft.ModuleId);
        doneDraft.Title = "Created at bottom";
        Assert.True(model.Create(doneDraft));
        Assert.Equal(countBeforeCancel + 1, model.Tasks.Count);
        Assert.Equal("Created at bottom", model.TasksIn(done)[^1].Title);

        settings.Set(SettingKey.NewTaskPosition, NewTaskPosition.Top);
        model.TaskDraft = null;
        model.BeginTaskFromLane(done, openDetails: true);
        var topDraft = model.TaskDraft!;
        topDraft.Title = "Created at top";
        Assert.True(model.Create(topDraft));
        Assert.Equal("Created at top", model.TasksIn(done)[0].Title);

        var staleLane = todo with { Id = "deleted-lane-id" };
        model.BeginNewTask(staleLane);
        Assert.Equal(todo.Id, model.TaskDraft!.LaneId);
    }

    [Fact]
    public void NewTasksGoWhereTheSettingSays()
    {
        using var temp = new TempStore(seeded: true);
        var settings = AppSettings.InMemory();
        var model = temp.Model(settings);
        model.Destination = Destination.Project(model.Projects[0].Id);
        var todo = model.BoardLanes.First(lane => lane.Status == TaskStatus.Todo);
        model.AddTask("Last", todo);
        Assert.Equal("Last", model.TasksIn(todo)[^1].Title);
        settings.Set(SettingKey.NewTaskPosition, NewTaskPosition.Top);
        model.AddTask("First", todo);
        Assert.Equal("First", model.TasksIn(todo)[0].Title);
    }

    [Fact]
    public void MovesTasksBetweenLanes()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        model.Destination = Destination.Project(model.Projects[0].Id);
        var task = model.Tasks.First(item => item.Title == "Compress hero images");
        Assert.True(model.CanMoveTask(task, 1));
        model.MoveTaskByLanes(task, 1);
        Assert.Equal(TaskStatus.Doing, model.Tasks.First(item => item.Id == task.Id).Status);
        var review = model.Lanes.First(lane => lane.Name == "Review");
        model.MoveTask(task.Id, review, 0);
        Assert.Equal(review.Id, model.TasksIn(review)[0].LaneId);
        Assert.Equal(task.Id, model.TasksIn(review)[0].Id);
    }

    [Fact]
    public void LocalTaskPatchesMatchStoreAfterReload()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        model.Destination = Destination.Project(model.Projects[0].Id);
        var todo = model.BoardLanes.First(lane => lane.Status == TaskStatus.Todo);
        var done = model.BoardLanes.First(lane => lane.Status == TaskStatus.Done);
        var bug = model.Labels.First(label => label.Name == "Bug");

        Assert.True(model.AddTask("Blocker", todo));
        Assert.True(model.AddTask("Dependent", todo));
        var blocker = model.TasksIn(todo).Single(t => t.Title == "Blocker");
        var dependent = model.TasksIn(todo).Single(t => t.Title == "Dependent");
        Assert.True(model.CreateItemLink(blocker.Id, LinkKind.Blocks, dependent.Id, null));
        Assert.True(model.IsBlocked(dependent.Id));

        model.ToggleLabel(bug, dependent);
        Assert.Contains(bug.Id, model.Tasks.Single(t => t.Id == dependent.Id).LabelIds);

        model.MoveTask(blocker.Id, done, 0);
        Assert.False(model.IsBlocked(dependent.Id));
        var beforeReloadOrder = model.TasksIn(done).Select(t => t.Id).ToList();
        model.ReloadTasks();
        Assert.Equal(beforeReloadOrder, model.TasksIn(done).Select(t => t.Id).ToList());
    }

    [Fact]
    public void DeletingALaneMovesItsTasksLeft()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        model.Destination = Destination.Project(model.Projects[0].Id);
        var review = model.Lanes.First(lane => lane.Name == "Review");
        var receiving = model.LaneReceivingTasks(review)!;
        Assert.Equal(TaskStatus.Doing, receiving.Status);
        model.DeleteLane(review);
        Assert.DoesNotContain(model.Lanes, lane => lane.Id == review.Id);
        Assert.Contains(model.TasksIn(receiving), task => task.Title == "Contact page copy");
    }

    [Fact]
    public void ArchiveRestoreAndDelete()
    {
        using var temp = new TempStore(seeded: true);
        var settings = AppSettings.InMemory();
        var model = temp.Model(settings);
        var web = model.Projects[0];
        model.Destination = Destination.Project(web.Id);
        var contact = model.Tasks.First(task => task.Title == "Contact page copy");
        model.SelectedTaskId = contact.Id;
        model.ArchiveTask(contact);
        Assert.Null(model.SelectedTaskId);
        Assert.Single(model.ArchivedTasks(web.Id));
        Assert.False(model.IsPinned(PinKind.Task, contact.Id, web.Id));
        model.RestoreTask(contact);
        Assert.Contains(model.Tasks, task => task.Id == contact.Id);

        model.RequestDelete(contact);
        Assert.Equal(contact.Id, model.TaskPendingDeletion?.Id);
        settings.Set(SettingKey.ConfirmDeletes, false);
        model.RequestDelete(contact);
        Assert.DoesNotContain(model.Tasks, task => task.Id == contact.Id);
    }

    [Fact]
    public void NewProjectDraftSavesOnlyOnCreate()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        model.BeginNewProject();
        Assert.NotNull(model.ProjectDraft);
        model.EditDraft(draft => draft with { Name = "Garden" });
        Assert.Equal("GAR", model.DraftKey);
        Assert.Equal(3, temp.Store.Projects(false).Count);
        model.CancelNewProject();
        Assert.Null(model.ProjectDraft);

        model.BeginNewProject();
        model.EditDraft(draft => draft with { Name = "Garden", Key = "gdn", ThemeColors = new() { "#46A758" } });
        model.DraftKeyEdited = true;
        Assert.True(model.CreateDraftProject());
        Assert.Null(model.ProjectDraft);
        var garden = model.SelectedProject!;
        Assert.Equal("GDN", garden.Key);
        Assert.Equal(new[] { "#46A758" }, garden.ThemeColors);
        Assert.Equal(ProjectTab.Overview, model.ProjectTab);
    }

    [Fact]
    public void PinsResolveToTheirItems()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        var web = model.Projects[0];
        var items = model.PinnedItems(web.Id);
        Assert.Equal("Contact page copy", items[0].Task?.Title);
        Assert.Equal("Launch", items[1].Module?.Name);
        model.MovePin(items[1].Pin.Id, 0);
        Assert.Equal("Launch", model.PinnedItems(web.Id)[0].Module?.Name);
    }

    [Fact]
    public void PicksUpOutsideChanges()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        model.Destination = Destination.Project(model.Projects[0].Id);
        Assert.False(model.PollOutsideChanges());
        using (var agent = ProjectStore.Open(temp.Path))
        {
            agent.CreateTask(model.Lanes[1].Id, "Written by an agent", false);
        }
        model.IsDragging = true;
        Assert.False(model.PollOutsideChanges());
        model.IsDragging = false;
        Assert.True(model.PollOutsideChanges());
        Assert.Contains(model.Tasks, task => task.Title == "Written by an agent");
    }

    [Fact]
    public void ErrorsShowAsMessages()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        var web = model.Projects[0];
        Assert.False(model.UpdateProject(web with { Key = "READ" }));
        Assert.False(string.IsNullOrEmpty(model.ErrorMessage));
    }

    [Fact]
    public void PaletteCommandsMatchWordPrefixes()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        model.Destination = Destination.Project(model.Projects[0].Id);
        Assert.Contains(PaletteCommand.Matching(model, "new work"), command => command.Id == "new-task");
        Assert.Contains(PaletteCommand.Matching(model, "swi read"), command => command.Title == "Switch to Reading List");
        Assert.Empty(PaletteCommand.Matching(model, "ork"));
        model.SelectedTaskId = model.Tasks[0].Id;
        var done = PaletteCommand.Available(model).Single(command => command.Id == "task-done");
        done.Run(model);
        Assert.Equal(TaskStatus.Done, model.Tasks.First(task => task.Id == model.SelectedTaskId || task.Title == "Dark mode for the blog").Status);
        PaletteCommand.Available(model).Single(command => command.Id == "tab-Modules").Run(model);
        Assert.Equal(ProjectTab.Modules, model.ProjectTab);
    }

    [Fact]
    public void SwitchingProjectsKeepsBoardLayoutAndBacklogColumn()
    {
        using var temp = new TempStore(seeded: true);
        var settingsPath = Path.Combine(temp.Folder, "settings.json");
        var settings = AppSettings.Load(settingsPath);
        var model = temp.Model(settings);
        var school = model.Projects[0];
        var main = model.Projects[1];

        model.Destination = Destination.Project(school.Id);
        Assert.Equal(school.Id, model.Settings.BoardProjectId);
        model.Settings.Set(SettingKey.WorkLayout, WorkLayout.List);
        model.Settings.Set(SettingKey.ShowBacklogColumn, false);

        model.Destination = Destination.Project(main.Id);
        Assert.Equal(main.Id, model.Settings.BoardProjectId);
        Assert.Equal(WorkLayout.Kanban, model.Settings.Choice(SettingKey.WorkLayout, WorkLayout.List));
        Assert.True(model.Settings.Bool(SettingKey.ShowBacklogColumn));
        model.Settings.Set(SettingKey.WorkLayout, WorkLayout.Kanban);
        model.Settings.Set(SettingKey.ShowBacklogColumn, true);

        model.Destination = Destination.Project(school.Id);
        Assert.Equal(WorkLayout.List, model.Settings.Choice(SettingKey.WorkLayout, WorkLayout.Kanban));
        Assert.False(model.Settings.Bool(SettingKey.ShowBacklogColumn));

        PaletteCommand.Available(model).Single(command => command.Id == "layout-kanban").Run(model);
        Assert.Equal(WorkLayout.Kanban, model.Settings.Choice(SettingKey.WorkLayout, WorkLayout.List));
        model.Destination = Destination.Project(main.Id);
        Assert.Equal(WorkLayout.Kanban, model.Settings.Choice(SettingKey.WorkLayout, WorkLayout.List));
        model.Destination = Destination.Project(school.Id);
        Assert.Equal(WorkLayout.Kanban, model.Settings.Choice(SettingKey.WorkLayout, WorkLayout.List));

        var reloaded = AppSettings.Load(settingsPath);
        var again = temp.Model(reloaded);
        again.Destination = Destination.Project(school.Id);
        Assert.Equal(WorkLayout.Kanban, again.Settings.Choice(SettingKey.WorkLayout, WorkLayout.List));
        Assert.False(again.Settings.Bool(SettingKey.ShowBacklogColumn));
        again.Destination = Destination.Project(main.Id);
        Assert.Equal(WorkLayout.Kanban, again.Settings.Choice(SettingKey.WorkLayout, WorkLayout.List));
        Assert.True(again.Settings.Bool(SettingKey.ShowBacklogColumn));
    }

    [Fact]
    public void BackupsKeepTheNewestFourteen()
    {
        using var temp = new TempStore(seeded: true);
        var settings = AppSettings.InMemory();
        var model = temp.Model(settings);
        var start = new DateTime(2026, 1, 1, 9, 0, 0);
        try
        {
            for (var day = 0; day < 16; day++)
            {
                Day.Now = () => start.AddDays(day);
                Assert.True(Backups.RunIfDue(model));
                Assert.False(Backups.RunIfDue(model));
            }
            var files = Directory.GetFiles(Backups.Folder(temp.Path), "*.json");
            Assert.Equal(Backups.Kept, files.Length);
            Assert.Contains(files, file => file.EndsWith("OpenBoard 2026-01-16T09-00-00.json"));
            settings.Set(SettingKey.AutomaticBackups, false);
            Day.Now = () => start.AddDays(40);
            Assert.False(Backups.RunIfDue(model));
        }
        finally
        {
            Day.Now = () => DateTime.Now;
        }
    }

    [Fact]
    public async Task BackgroundBackupWritesFileAndRespectsSchedule()
    {
        using var temp = new TempStore(seeded: true);
        var settings = AppSettings.InMemory();
        var now = new DateTime(2026, 2, 1, 10, 0, 0);
        try
        {
            Day.Now = () => now;
            string? error = null;
            Assert.True(await Backups.RunIfDueAsync(temp.Path, settings, msg => error = msg));
            Assert.Null(error);
            Assert.Single(Directory.GetFiles(Backups.Folder(temp.Path), "*.json"));
            Assert.False(await Backups.RunIfDueAsync(temp.Path, settings, msg => error = msg));
        }
        finally
        {
            Day.Now = () => DateTime.Now;
        }
    }

    [Fact]
    public void SaveAndApplyKeepOutsideEditsToUnchangedFields()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        var web = model.Projects[0];
        model.Destination = Destination.Project(web.Id);
        var task = model.Tasks[0];
        var otherLane = model.Lanes.First(lane => lane.Id != task.LaneId);
        var extraLabel = model.Labels.First(label => !task.LabelIds.Contains(label.Id));

        // Open sheet before an agent updates priority, labels, and lane directly in SQLite.
        model.OpenInSheet(task);
        var draft = model.TaskDraft!;
        draft.Title = "Updated in sheet";

        using (var agent = ProjectStore.Open(temp.Path))
        {
            agent.UpdateTask(task with { Priority = Priority.Urgent });
            agent.SetTaskLabels(task.Id, task.LabelIds.Append(extraLabel.Id));
            agent.MoveTask(task.Id, otherLane.Id, 0);
        }

        Assert.True(model.Apply(draft));
        var afterSheet = model.Tasks.First(item => item.Id == task.Id);
        Assert.Equal("Updated in sheet", afterSheet.Title);
        Assert.Equal(Priority.Urgent, afterSheet.Priority);
        Assert.Contains(extraLabel.Id, afterSheet.LabelIds);
        Assert.Equal(otherLane.Id, afterSheet.LaneId);

        // Stale RenameTask also preserves a concurrent priority change from outside.
        using (var agent = ProjectStore.Open(temp.Path))
        {
            agent.UpdateTask(afterSheet with { Priority = Priority.Low });
        }

        model.RenameTask(afterSheet, "Renamed on board");
        var afterRename = model.Tasks.First(item => item.Id == task.Id);
        Assert.Equal("Renamed on board", afterRename.Title);
        Assert.Equal(Priority.Low, afterRename.Priority);
    }

    [Fact]
    public void RestoreChangeRevertsAHistoryEntry()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        var web = model.Projects[0];
        model.Destination = Destination.Project(web.Id);
        var task = model.Tasks[0];

        model.SetPriority(Priority.High, task);
        var afterHigh = model.Tasks.First(item => item.Id == task.Id);
        model.SetPriority(Priority.Urgent, afterHigh);
        Assert.Equal(Priority.Urgent, model.Tasks.First(item => item.Id == task.Id).Priority);

        var history = model.History(model.Tasks.First(item => item.Id == task.Id));
        var highEntry = history.First(change => change.Field == "priority" && change.NewValue == "High");
        Assert.True(highEntry.CanRestore);
        Assert.False((highEntry with { Field = "agent" }).CanRestore);
        Assert.False((highEntry with { Field = "links" }).CanRestore);

        model.RestoreChange(highEntry);
        Assert.Equal(Priority.High, model.Tasks.First(item => item.Id == task.Id).Priority);

        // Restoring the "created" entry is ignored cleanly without error.
        var created = history.First(change => change.Field == "created");
        model.RestoreChange(created);
        Assert.Equal(Priority.High, model.Tasks.First(item => item.Id == task.Id).Priority);
        Assert.Null(model.ErrorMessage);
    }

    [Fact]
    public void OnboardingClassifiesFreshVsExistingAndRoutesFlows()
    {
        var fresh = new Onboarding.LaunchProfile(StoreExistedBeforeOpen: false, SettingsExistedBeforeLoad: false, IsSeededTest: false);
        var existingStore = new Onboarding.LaunchProfile(StoreExistedBeforeOpen: true, SettingsExistedBeforeLoad: false, IsSeededTest: false);
        var existingSettings = new Onboarding.LaunchProfile(StoreExistedBeforeOpen: false, SettingsExistedBeforeLoad: true, IsSeededTest: false);
        var seeded = new Onboarding.LaunchProfile(StoreExistedBeforeOpen: false, SettingsExistedBeforeLoad: false, IsSeededTest: true);

        // Fresh empty profile shows welcome; cancel returns to welcome without persisting completion.
        using (var temp = new TempStore(seeded: false))
        {
            var settings = AppSettings.InMemory();
            var model = new AppModel(temp.Store, temp.Path, settings, fresh, supportsDefaultGrain: true);
            Assert.True(model.IsShowingWelcome);
            Assert.Equal(0, settings.Double(SettingKey.OnboardingVersion));

            model.StartProjectFromWelcome();
            Assert.False(model.IsShowingWelcome);
            Assert.NotNull(model.ProjectDraft);
            Assert.Equal(Onboarding.DefaultProjectGrain, model.ProjectDraft!.ThemeGrain);

            model.CancelNewProject();
            Assert.True(model.IsShowingWelcome);
            Assert.Null(model.ProjectDraft);
            Assert.Empty(temp.Store.Projects(true));
            Assert.Equal(0, settings.Double(SettingKey.OnboardingVersion));

            // Create from welcome lands directly on the Board and persists onboarding completion.
            model.StartProjectFromWelcome();
            model.DraftKeyEdited = true;
            model.EditDraft(draft => draft with { Name = "First Space", Key = "1" });
            Assert.NotNull(model.DraftKeyError);
            model.EditDraft(draft => draft with { Key = "A!" });
            Assert.NotNull(model.DraftKeyError);
            model.EditDraft(draft => draft with { Key = "SPACE" });
            Assert.Null(model.DraftKeyError);
            Assert.True(model.CreateDraftProject());
            Assert.False(model.IsShowingWelcome);
            Assert.Equal(ProjectTab.WorkItems, model.ProjectTab);
            Assert.Equal(Onboarding.CurrentVersion, settings.Double(SettingKey.OnboardingVersion));
            Assert.Equal(Onboarding.DefaultProjectGrain, model.SelectedProject!.ThemeGrain);
            Assert.Equal("SPACE", model.SelectedProject.Key);
            Assert.True(model.ShowFirstTaskAction);
            Assert.Empty(model.Tasks);
            temp.Store.CreateTask(model.Lanes[1].Id, "First task", false);
            model.ReloadTasks();
            Assert.False(model.ShowFirstTaskAction);
        }

        // Low-end system disables default grain on new project drafts.
        using (var temp = new TempStore(seeded: false))
        {
            var settings = AppSettings.InMemory();
            var model = new AppModel(temp.Store, temp.Path, settings, fresh, supportsDefaultGrain: false);
            model.StartProjectFromWelcome();
            Assert.Equal(0, model.ProjectDraft!.ThemeGrain);
            model.CancelNewProject();
            model.SkipWelcome();
            Assert.False(model.IsShowingWelcome);
            Assert.True(model.Destination.IsHome);
            Assert.Equal(Onboarding.CurrentVersion, settings.Double(SettingKey.OnboardingVersion));

            // Relaunch after skip does not show welcome again.
            var relaunched = new AppModel(temp.Store, temp.Path, settings, fresh, supportsDefaultGrain: false);
            Assert.False(relaunched.IsShowingWelcome);
        }

        // Existing store, existing settings, seeded tests, and archived-only stores never show welcome.
        using (var temp = new TempStore(seeded: false))
        {
            Assert.False(new AppModel(temp.Store, temp.Path, AppSettings.InMemory(), existingStore).IsShowingWelcome);
            Assert.False(new AppModel(temp.Store, temp.Path, AppSettings.InMemory(), existingSettings).IsShowingWelcome);
            Assert.False(new AppModel(temp.Store, temp.Path, AppSettings.InMemory(), seeded).IsShowingWelcome);

            var archived = temp.Store.CreateProject("Old Project");
            temp.Store.SetProjectArchived(archived.Id, true);
            Assert.False(new AppModel(temp.Store, temp.Path, AppSettings.InMemory(), fresh).IsShowingWelcome);
        }

        // Import failure keeps welcome recoverable; valid import completes onboarding and opens Board.
        string validExport;
        using (var src = new TempStore(seeded: true)) validExport = src.Store.ExportJson();
        using (var temp = new TempStore(seeded: false))
        {
            var settings = AppSettings.InMemory();
            var model = new AppModel(temp.Store, temp.Path, settings, fresh);
            Assert.True(model.IsShowingWelcome);
            Assert.Null(model.ImportJson("{not valid json", ImportMode.Merge));
            Assert.True(model.IsShowingWelcome);
            Assert.Equal(0, settings.Double(SettingKey.OnboardingVersion));

            var summary = model.ImportJson(validExport, ImportMode.Merge);
            Assert.NotNull(summary);
            Assert.False(model.IsShowingWelcome);
            Assert.Equal(ProjectTab.WorkItems, model.ProjectTab);
            Assert.Equal(Onboarding.CurrentVersion, settings.Double(SettingKey.OnboardingVersion));
        }
    }
}
