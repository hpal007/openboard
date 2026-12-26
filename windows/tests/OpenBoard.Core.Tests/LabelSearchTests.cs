using OpenBoard.Core;
using Xunit;

namespace OpenBoard.Core.Tests;

public class LabelSearchTests
{
    [Fact]
    public void FindsUnusedLabelsAcrossProjectsAndOpensTheirFilter()
    {
        using var temp = new TempStore(seeded: true);
        var project = temp.Store.Projects(false).Last();
        var label = temp.Store.CreateLabel(project.Id, "Quiet Moon", "blue");
        var model = temp.Model();
        Assert.Empty(model.SearchLabels(" "));
        Assert.Empty(model.SearchLabels("moon unknown"));
        Assert.Equal(label.Id, Assert.Single(model.SearchLabels($"{project.Key} MOON")).Id);
        model.Destination = Destination.Project(project.Id);
        model.ShowWorkItems(label: label);
        Assert.Contains(label.Id, model.LabelFilter);
    }
}
