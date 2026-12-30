using OpenBoard.Core;
using Xunit;

namespace OpenBoard.Core.Tests;

public class LabelDeleteTests
{
    [Fact]
    public void AskingToDeleteALabelTouchesNothingUntilConfirmed()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        var project = model.Projects.First();
        model.Destination = Destination.Project(project.Id);
        var label = model.Labels.First(item => model.Tasks.Any(task => task.LabelIds.Contains(item.Id)));
        var projects = model.Projects.Count;
        var tasks = temp.Store.Tasks(project.Id).Count;

        model.LabelPendingDeletion = label;
        Assert.Equal(Presentation.LabelDeletion, model.OpenPresentation);
        Assert.Null(model.ProjectPendingDeletion);

        model.CloseAll();
        Assert.Null(model.LabelPendingDeletion);
        Assert.Contains(temp.Store.Labels(project.Id), item => item.Id == label.Id);

        model.DeleteLabel(label);
        Assert.DoesNotContain(temp.Store.Labels(project.Id), item => item.Id == label.Id);
        Assert.Equal(projects, model.Projects.Count);
        Assert.Equal(tasks, temp.Store.Tasks(project.Id).Count);
        Assert.DoesNotContain(temp.Store.Tasks(project.Id), task => task.LabelIds.Contains(label.Id));
    }

    [Fact]
    public void OpeningAnotherDialogDropsTheLabelQuestion()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        model.Destination = Destination.Project(model.Projects.First().Id);
        model.LabelPendingDeletion = model.Labels.First();
        model.IsManagingProjects = true;
        Assert.Null(model.LabelPendingDeletion);
        Assert.Equal(Presentation.ManageProjects, model.OpenPresentation);
    }
}
