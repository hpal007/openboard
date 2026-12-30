using OpenBoard.Core;
using Xunit;

namespace OpenBoard.Core.Tests;

public class HeaderRenameTests
{
    [Fact]
    public void EnterSavesChangedNameAndRedrawsUnchangedOrBlank()
    {
        var state = new HeaderRenameState();
        var gen1 = state.Begin("p1", "Website");
        var renamed = state.Commit(gen1, "p1", "  Web App  ");
        Assert.True(renamed.ShouldRename);
        Assert.Equal("Web App", renamed.NewName);
        Assert.False(state.IsRenaming);

        var gen2 = state.Begin("p1", "Web App");
        var unchanged = state.Commit(gen2, "p1", "Web App");
        Assert.False(unchanged.ShouldRename);
        Assert.True(unchanged.ShouldRedraw);
        Assert.False(state.IsRenaming);

        var gen3 = state.Begin("p1", "Web App");
        var blank = state.Commit(gen3, "p1", "   ");
        Assert.False(blank.ShouldRename);
        Assert.True(blank.ShouldRedraw);
        Assert.False(state.IsRenaming);
    }

    [Fact]
    public void EscapeCancelsWithoutSavingAndRejectsTrailingBlur()
    {
        var state = new HeaderRenameState();
        var gen = state.Begin("p1", "Website");
        var cancelled = state.Cancel(gen, "p1");
        Assert.False(cancelled.ShouldRename);
        Assert.True(cancelled.ShouldRedraw);
        Assert.False(state.IsRenaming);

        Assert.Equal(HeaderRenameOutcome.None, state.OnLostFocus(gen, "p1", "Draft"));
    }

    [Fact]
    public void StaleGenerationOrProjectIdCannotCommitOrCancelNewRename()
    {
        var state = new HeaderRenameState();
        var gen1 = state.Begin("p1", "Website");
        var gen2 = state.Begin("p2", "Mobile");

        Assert.False(state.IsActive(gen1, "p1"));
        Assert.Equal(HeaderRenameOutcome.None, state.OnLostFocus(gen1, "p1", "Stale"));
        Assert.Equal(HeaderRenameOutcome.None, state.Commit(gen1, "p1", "Stale"));
        Assert.Equal(HeaderRenameOutcome.None, state.Cancel(gen1, "p1"));
        Assert.Equal(HeaderRenameOutcome.None, state.Commit(gen2, "p1", "Wrong Project"));
        Assert.True(state.IsRenaming);
        Assert.Equal("p2", state.ProjectId);

        var committed = state.Commit(gen2, "p2", "Mobile App");
        Assert.True(committed.ShouldRename);
        Assert.Equal("Mobile App", committed.NewName);
        Assert.False(state.IsRenaming);
    }

    [Fact]
    public void LostFocusCommitsRenameImmediatelyBeforeIconPickerOpens()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        var project = model.Projects[0];
        model.Destination = Destination.Project(project.Id);

        var state = new HeaderRenameState();
        var gen = state.Begin(project.Id, project.Name);
        var blur = state.OnLostFocus(gen, project.Id, "Renamed Web");
        Assert.True(blur.ShouldRename);
        Assert.Equal("Renamed Web", blur.NewName);
        Assert.False(state.IsRenaming);

        model.RenameProject(project, blur.NewName!);
        model.ChangeIcon(model.SelectedProject!);

        Assert.Equal("Renamed Web", model.SelectedProject!.Name);
        Assert.Equal(project.Id, model.IconEditorProjectId);
        // Duplicate commit when icon click fires after blur is a no-op.
        Assert.Equal(HeaderRenameOutcome.None, state.Commit(gen, project.Id, "Renamed Web"));
    }

    [Fact]
    public void LeavingPageOrSwitchingToHomeCommitsOriginalProjectOnce()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        var project = model.Projects[0];
        model.Destination = Destination.Project(project.Id);

        var state = new HeaderRenameState();
        var gen = state.Begin(project.Id, project.Name);
        model.Destination = Destination.Home;
        var leave = state.OnLeavePage("Portal");
        Assert.True(leave.ShouldRename);
        Assert.Equal("Portal", leave.NewName);
        Assert.False(leave.ShouldRedraw);
        Assert.False(state.IsRenaming);

        model.RenameProject(project, leave.NewName!);
        Assert.Equal("Portal", temp.Store.Projects(false).First(item => item.Id == project.Id).Name);

        // Late blur from detached textbox cannot commit again.
        Assert.Equal(HeaderRenameOutcome.None, state.OnLostFocus(gen, project.Id, "Stale"));
    }

    [Fact]
    public void ImeCompositionSuppressesHeaderEnterAndEscape()
    {
        Assert.True(CompositionGuard.ShouldSuppressKey(isComposing: true, isEnterOrEscape: true));
        Assert.False(CompositionGuard.ShouldSuppressKey(isComposing: false, isEnterOrEscape: true));
    }
}
