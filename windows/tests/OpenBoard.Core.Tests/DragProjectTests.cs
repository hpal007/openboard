using OpenBoard.Core;
using Xunit;

namespace OpenBoard.Core.Tests;

public class DragProjectTests
{
    [Fact]
    public void MovingProjectPersistsOrderAndKeepsSelection()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        var first = model.Projects.First();
        model.Destination = Destination.Project(first.Id);
        model.MoveProject(first.Id, model.Projects.Count - 1);
        Assert.Equal(first.Id, model.Destination.ProjectId);
        Assert.Equal(first.Id, temp.Store.Projects(false).Last().Id);
        model.MoveProject(first.Id, 0);
        Assert.Equal(first.Id, temp.Store.Projects(false).First().Id);
    }

    [Fact]
    public void ManageProjectsDragAcceptsOnlyOwnValidDifferentProjectPayload()
    {
        Assert.True(ProjectReorderDrag.CanAccept("p1", "p2", hasText: true));
        Assert.False(ProjectReorderDrag.CanAccept(null, "p2", hasText: true));
        Assert.False(ProjectReorderDrag.CanAccept("p1", "p1", hasText: true));
        Assert.False(ProjectReorderDrag.CanAccept("p1", "p2", hasText: false));

        var payload = ProjectReorderDrag.Encode("p1");
        Assert.Equal("p1", ProjectReorderDrag.TryResolveSource("p1", "p2", payload));
        Assert.Null(ProjectReorderDrag.TryResolveSource("p1", "p1", payload));
        Assert.Null(ProjectReorderDrag.TryResolveSource("p3", "p2", payload));
        Assert.Null(ProjectReorderDrag.TryResolveSource(null, "p2", payload));
        Assert.Null(ProjectReorderDrag.TryResolveSource("p1", "p2", "foreign text"));
        Assert.Null(ProjectReorderDrag.TryResolveSource("p1", "p2", ProjectReorderDrag.PayloadPrefix));
    }

    [Fact]
    public void ResolvedManageProjectsDropReordersInBothDirectionsAndPersistsAcrossReopen()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        var active = model.AllProjects().Where(project => !project.Archived).ToList();
        var first = active[0];
        var second = active[1];

        // Downward adjacent move.
        var down = ProjectReorderDrag.TryResolveDrop(model.AllProjects(), first.Id, second.Id, ProjectReorderDrag.Encode(first.Id));
        Assert.NotNull(down);
        Assert.Equal((first.Id, 1), down.Value);
        model.MoveProject(down.Value.SourceId, down.Value.TargetIndex);
        Assert.Equal(second.Id, model.AllProjects().Where(p => !p.Archived).ElementAt(0).Id);
        Assert.Equal(first.Id, model.AllProjects().Where(p => !p.Archived).ElementAt(1).Id);

        // Upward adjacent move back to index 0, and verify persistence on a fresh AppModel.
        var up = ProjectReorderDrag.TryResolveDrop(model.AllProjects(), first.Id, second.Id, ProjectReorderDrag.Encode(first.Id));
        Assert.NotNull(up);
        Assert.Equal((first.Id, 0), up.Value);
        model.MoveProject(up.Value.SourceId, up.Value.TargetIndex);
        Assert.Equal(first.Id, temp.Model().AllProjects().Where(p => !p.Archived).First().Id);
    }

    [Fact]
    public void DropResolutionTracksLiveOrderAndRejectsArchivedOrDeletedProjects()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        // Ensure at least three active projects so an external reorder changes target index.
        temp.Store.CreateProject("Extra");
        model.Reload();
        var active = model.AllProjects().Where(project => !project.Archived).ToList();
        Assert.True(active.Count >= 3);
        var source = active[0];
        var target = active[1];
        var last = active[^1];

        // External reorder moves target to the end before drop resolves; live resolution uses target's new index.
        model.MoveProject(target.Id, active.Count - 1);
        var live = ProjectReorderDrag.TryResolveDrop(model.AllProjects(), source.Id, target.Id, ProjectReorderDrag.Encode(source.Id));
        Assert.NotNull(live);
        Assert.Equal(active.Count - 1, live.Value.TargetIndex);

        // Archiving the target or source invalidates the drop.
        model.ArchiveProject(target);
        Assert.Null(ProjectReorderDrag.TryResolveDrop(model.AllProjects(), source.Id, target.Id, ProjectReorderDrag.Encode(source.Id)));

        // Nonexistent/deleted project ID invalidates the drop.
        Assert.Null(ProjectReorderDrag.TryResolveDrop(model.AllProjects(), source.Id, "missing-id", ProjectReorderDrag.Encode(source.Id)));
        Assert.NotNull(ProjectReorderDrag.TryResolveDrop(model.AllProjects(), source.Id, last.Id, ProjectReorderDrag.Encode(source.Id)));
    }

    [Fact]
    public void SessionInvalidatesStaleCompletionsAndClosedDialogs()
    {
        var session = new ProjectReorderSession();
        var gen1 = session.BeginDrag("p1");
        Assert.True(session.CanAccept("p2", hasText: true));
        var (capturedGen, capturedId) = session.CaptureForDrop();
        Assert.Equal(gen1, capturedGen);
        Assert.Equal("p1", capturedId);

        // A newer drag starts before gen1's async completion finishes.
        var gen2 = session.BeginDrag("p2");
        Assert.False(session.IsCurrent(gen1));
        Assert.True(session.IsCurrent(gen2));

        // Ending gen1 must NOT clear gen2's active drag.
        session.EndDrag(gen1);
        Assert.Equal("p2", session.DraggingProjectId);
        Assert.True(session.CanAccept("p1", hasText: true));

        // Render invalidation rejects in-flight gen2.
        session.Invalidate();
        Assert.False(session.IsCurrent(gen2));
        Assert.Null(session.DraggingProjectId);

        // Closing the dialog prevents new drags and invalidates existing ones.
        var gen3 = session.BeginDrag("p1");
        session.Close();
        Assert.False(session.IsCurrent(gen3));
        Assert.False(session.CanAccept("p2", hasText: true));
        Assert.Equal(0, session.BeginDrag("p1"));
    }
}
