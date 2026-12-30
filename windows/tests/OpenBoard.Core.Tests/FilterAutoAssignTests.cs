using OpenBoard.Core;
using Xunit;

namespace OpenBoard.Core.Tests;

public class FilterAutoAssignTests
{
    [Fact]
    public void BeginNewTaskAndCreateSeedActiveLabelAndModuleFilters()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        var web = model.Projects[0];
        model.Destination = Destination.Project(web.Id);
        var bug = model.Labels.First(label => label.Name == "Bug");
        var design = model.Labels.First(label => label.Name == "Design");
        var launch = model.Modules.First(module => module.Name == "Launch");
        var todo = model.Lanes.First(lane => lane.Status == TaskStatus.Todo);

        // Single label filter
        model.ShowWorkItems(label: bug);
        model.BeginNewTask(todo);
        var draft = model.TaskDraft!;
        Assert.Equal(new[] { bug.Id }, draft.LabelIds);
        Assert.Null(draft.ModuleId);
        draft.Title = "Sheet bug";
        Assert.True(model.Create(draft));
        var sheetBug = model.Tasks.First(task => task.Title == "Sheet bug");
        Assert.Equal(new[] { bug.Id }, sheetBug.LabelIds);
        Assert.True(model.MatchesFilters(sheetBug));

        // Multiple labels + module filter, ignoring unknown label ID
        model.LabelFilter = new HashSet<string> { bug.Id, design.Id, "stale-label" };
        model.ModuleFilter = launch.Id;
        model.BeginNewTask(todo);
        draft = model.TaskDraft!;
        Assert.Equal(new[] { bug.Id, design.Id }.Order(), draft.LabelIds.Order());
        Assert.Equal(launch.Id, draft.ModuleId);
        draft.Title = "Sheet multi";
        Assert.True(model.Create(draft));
        var sheetMulti = model.Tasks.First(task => task.Title == "Sheet multi");
        Assert.Equal(new[] { bug.Id, design.Id }.Order(), sheetMulti.LabelIds.Order());
        Assert.Equal(launch.Id, sheetMulti.ModuleId);
        Assert.True(model.MatchesFilters(sheetMulti));

        // No filters -> empty labels and null module
        model.ClearFilters();
        model.BeginNewTask(todo);
        draft = model.TaskDraft!;
        Assert.Empty(draft.LabelIds);
        Assert.Null(draft.ModuleId);
    }

    [Fact]
    public void NewItemsTakeTheTypeAndPriorityFilters()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        var other = model.Projects[1];
        model.Destination = Destination.Project(model.Projects[0].Id);
        var todo = model.Lanes.First(lane => lane.Status == TaskStatus.Todo);

        model.KindFilter = new HashSet<TaskKind> { TaskKind.Bug };
        model.PriorityFilter = new HashSet<Priority> { Priority.Urgent };
        model.BeginNewTask(todo);
        var draft = model.TaskDraft!;
        Assert.Equal(TaskKind.Bug, draft.Kind);
        Assert.Equal(Priority.Urgent, draft.Priority);
        draft.Title = "Sheet typed";
        Assert.True(model.Create(draft));
        Assert.True(model.AddTask("Inline typed", todo));
        Assert.All(new[] { "Sheet typed", "Inline typed" },
            title => Assert.True(model.MatchesFilters(model.Tasks.First(task => task.Title == title))));

        // Several: the first of the menu, unless what a new item has anyway passes.
        model.KindFilter = new HashSet<TaskKind> { TaskKind.Bug, TaskKind.Feature };
        model.PriorityFilter = new HashSet<Priority> { Priority.Low, Priority.None };
        Assert.True(model.AddTask("Several", todo));
        var several = model.Tasks.First(task => task.Title == "Several");
        Assert.Equal(TaskKind.Feature, several.Kind);
        Assert.Equal(Priority.None, several.Priority);

        var otherTodo = model.LanesFor(other.Id).First(lane => lane.Status == TaskStatus.Todo);
        Assert.True(model.AddTask("Other typed", otherTodo));
        var otherCreated = model.Store.Tasks(other.Id).First(task => task.Title == "Other typed");
        Assert.Equal(TaskKind.Task, otherCreated.Kind);
        Assert.Equal(Priority.None, otherCreated.Priority);
    }

    [Fact]
    public void InlineAddTaskAppliesActiveFiltersOnlyForSelectedProject()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        var web = model.Projects[0];
        var other = model.Projects[1];
        model.Destination = Destination.Project(web.Id);
        var bug = model.Labels.First(label => label.Name == "Bug");
        var design = model.Labels.First(label => label.Name == "Design");
        var launch = model.Modules.First(module => module.Name == "Launch");
        var todo = model.Lanes.First(lane => lane.Status == TaskStatus.Todo);

        model.LabelFilter = new HashSet<string> { bug.Id, design.Id, "stale-label" };
        model.ModuleFilter = launch.Id;
        Assert.True(model.AddTask("Inline filtered", todo));
        var created = model.Tasks.First(task => task.Title == "Inline filtered");
        Assert.Equal(new[] { bug.Id, design.Id }.Order(), created.LabelIds.Order());
        Assert.Equal(launch.Id, created.ModuleId);
        Assert.True(model.MatchesFilters(created));

        var otherTodo = model.LanesFor(other.Id).First(lane => lane.Status == TaskStatus.Todo);
        Assert.True(model.AddTask("Other project task", otherTodo));
        var otherCreated = model.Store.Tasks(other.Id).First(task => task.Title == "Other project task");
        Assert.Empty(otherCreated.LabelIds);
        Assert.Null(otherCreated.ModuleId);
    }
}
