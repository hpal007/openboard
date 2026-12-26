using OpenBoard.Core;
using Xunit;

namespace OpenBoard.Core.Tests;

public class SettingsAtomicTests
{
    [Fact]
    public void InvalidProjectKeyDoesNotCommitTheDraftLabels()
    {
        using var temp = new TempStore(seeded: true);
        var store = temp.Store;
        var projects = store.Projects(false);
        var project = projects[0];
        var before = store.Labels(project.Id);
        var renamed = before[0] with { Name = "Changed" };
        var added = new TaskLabel { ProjectId = project.Id, Name = "Pending", Color = "blue" };
        var edits = new[] { renamed, added };
        var removed = new[] { before[1].Id };
        Assert.Throws<CoreException>(() => store.SaveProjectLabels(project with { Key = projects[1].Key }, edits, removed));
        Assert.Equal(before, store.Labels(project.Id));
        store.SaveProjectLabels(project, edits, removed);
        var after = store.Labels(project.Id);
        Assert.Contains(after, label => label.Name == added.Name);
        Assert.Contains(after, label => label.Name == renamed.Name);
        Assert.DoesNotContain(after, label => label.Id == removed[0]);
    }
}
