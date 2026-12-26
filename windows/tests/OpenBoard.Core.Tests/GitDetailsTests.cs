using OpenBoard.Core;
using Xunit;

namespace OpenBoard.Core.Tests;

public class GitDetailsTests
{
    [Fact]
    public void RepositoryAndCommitFieldsRoundTripWithoutChangingOtherTaskData()
    {
        using var temp = new TempStore(seeded: true);
        var store = temp.Store;
        var project = store.Projects(false).First();
        var task = store.Tasks(project.Id).First();
        Assert.Empty(store.Repository(project.Id));
        Assert.Throws<CoreException>(() => store.SetRepository(project.Id, "relative/path"));
        Assert.Throws<CoreException>(() => store.SetCommit(task, "abcdef0"));
        Assert.Null(store.SetCommit(task, null).CommitId);
        var edited = store.UpdateTask(task with { Title = "Changed", CommitId = "abcdef0" });
        Assert.Equal("Changed", edited.Title);
        Assert.Null(edited.CommitId);
        Assert.Null(edited.CommitDate);
    }
}
