using OpenBoard.Core;
using Xunit;

namespace OpenBoard.Core.Tests;

public class ModuleConfirmTests
{
    [Fact]
    public void CancelPreservesModuleAndConfirmKeepsItsTasks()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        var project = model.Projects.First();
        model.Destination = Destination.Project(project.Id);
        var module = model.Modules.First();
        var count = model.Tasks.Count;
        model.ModulePendingDeletion = module;
        Assert.Equal(Presentation.ModuleDeletion, model.OpenPresentation);
        model.CloseAll();
        Assert.Null(model.ModulePendingDeletion);
        Assert.Contains(temp.Store.Modules(project.Id), item => item.Id == module.Id);
        model.DeleteModule(module);
        Assert.DoesNotContain(temp.Store.Modules(project.Id), item => item.Id == module.Id);
        Assert.Equal(count, temp.Store.Tasks(project.Id).Count);
    }
}
