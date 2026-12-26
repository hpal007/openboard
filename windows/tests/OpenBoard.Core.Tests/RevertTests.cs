using OpenBoard.Core;
using Xunit;

namespace OpenBoard.Core.Tests;

public class RevertTests
{
    [Fact]
    public void TheValueThereNowHasNothingToRevert()
    {
        TaskChange Entry(long seq, string field, string outcome = "") => new() { Seq = seq, Field = field, Outcome = outcome };
        var history = new[]
        {
            Entry(1, "created"), Entry(2, "title"), Entry(3, "priority"), Entry(4, "title"), Entry(5, "archived"),
            Entry(6, "restored"), Entry(7, "title", "older"), Entry(8, "title", "refused"), Entry(9, "outside link"),
            Entry(10, "deleted"),
        };
        Assert.Equal(new long[] { 2, 5, 7, 10 }, TaskChange.Revertible(history).Order());
    }

    [Fact]
    public void RevertingAnOlderValueMakesItTheCurrentOne()
    {
        using var temp = new TempStore(seeded: true);
        var id = temp.Store.Tasks(temp.Store.Projects(false)[0].Id)[0].Id;
        TaskItem Task() => temp.Store.Tasks(temp.Store.Projects(false)[0].Id).First(task => task.Id == id);
        temp.Store.UpdateTask(Task() with { Title = "One" });
        temp.Store.UpdateTask(Task() with { Priority = Priority.Low });
        temp.Store.UpdateTask(Task() with { Title = "Two" });

        var one = temp.Store.TaskHistory(id).First(change => change.NewValue == "One");
        Assert.Contains(one.Seq, TaskChange.Revertible(temp.Store.TaskHistory(id)));
        temp.Store.RestoreChange($"t{one.Seq}");
        Assert.Equal("One", Task().Title);
        var newest = temp.Store.TaskHistory(id).Where(change => change.Field == "title").MaxBy(change => change.Seq)!;
        Assert.DoesNotContain(newest.Seq, TaskChange.Revertible(temp.Store.TaskHistory(id)));
    }

    [Fact]
    public void EveryEntryThatOffersRevertCanBeReverted()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        var web = model.Projects[0];
        model.Destination = Destination.Project(web.Id);
        var id = model.Tasks.First(task => task.LabelIds.Count == 1).Id;
        TaskItem Task() => temp.Store.Tasks(web.Id).First(task => task.Id == id);
        var store = temp.Store;

        store.UpdateTask(Task() with { Title = "New title" });
        store.UpdateTask(Task() with { Notes = "New notes" });
        store.UpdateTask(Task() with { Kind = TaskKind.Bug, Priority = Priority.High, DueDate = "2026-12-31" });
        store.UpdateTask(Task() with { ModuleId = store.Modules(web.Id).First(module => module.Id != Task().ModuleId).Id });
        store.SetTaskLabels(id, Array.Empty<string>());
        store.MoveTask(id, store.Lanes(web.Id).First(lane => lane.Id != Task().LaneId).Id, 0);
        store.CreateItemLink(id, LinkKind.Evidence, null, "https://example.com");
        store.ClaimTask(id, "claude");
        store.ReleaseTask(id);
        store.ArchiveTask(id);
        store.RestoreTask(id);

        var history = store.TaskHistory(id);
        foreach (var field in new[] { "title", "notes", "type", "priority", "due date", "module", "labels", "status", "archived", "restored" })
            Assert.Contains(history, change => change.Field == field && change.CanRestore);
        foreach (var change in history.Where(change => change.CanRestore)) store.RestoreChange($"t{change.Seq}");
        foreach (var field in new[] { "created", "agent", "links", "outside link", "number", "commit date" })
            Assert.False(new TaskChange { Seq = 1, Field = field }.CanRestore);
        foreach (var change in history.Where(change => !change.CanRestore))
            Assert.Throws<CoreException>(() => store.RestoreChange($"t{change.Seq}"));
    }
}
