using OpenBoard.Core;
using Xunit;

namespace OpenBoard.Core.Tests;

public class ParentRevertTests
{
    [Fact]
    public void AParentChangeCanBeReverted()
    {
        using var temp = new TempStore(seeded: true);
        var tasks = temp.Store.Tasks(temp.Store.Projects(false)[0].Id);
        var child = temp.Store.UpdateTask(tasks[1] with { ParentId = tasks[0].Id });
        temp.Store.UpdateTask(child with { ParentId = null });

        var set = temp.Store.TaskHistory(child.Id).First(change => change.Field == "parent" && change.NewValue.Length > 0);
        Assert.True(set.CanRestore);
        temp.Store.RestoreChange($"t{set.Seq}");
        Assert.Equal(tasks[0].Id, temp.Store.Tasks(child.ProjectId).First(task => task.Id == child.Id).ParentId);
    }
}
