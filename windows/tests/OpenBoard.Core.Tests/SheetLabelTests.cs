using OpenBoard.Core;
using Xunit;

namespace OpenBoard.Core.Tests;

public class SheetLabelTests
{
    [Fact]
    public void ChangingLabelsInTheSheetKeepsOnesAnAgentAddedMeanwhile()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        var web = model.Projects[0];
        model.Destination = Destination.Project(web.Id);
        var task = model.Tasks.First(item => item.LabelIds.Count == 1);
        var kept = task.LabelIds[0];
        var others = model.Labels.Select(label => label.Id).Where(id => id != kept).ToList();

        model.OpenInSheet(task);
        var draft = model.TaskDraft!;
        draft.LabelIds.Remove(kept);
        draft.LabelIds.Add(others[0]);
        using (var agent = ProjectStore.Open(temp.Path)) agent.SetTaskLabels(task.Id, task.LabelIds.Append(others[1]));

        Assert.True(model.Apply(draft));
        var saved = model.Tasks.First(item => item.Id == task.Id);
        Assert.Equal(others.Take(2).Order(), saved.LabelIds.Order());
    }
}
