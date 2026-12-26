using System.Text.Json.Nodes;
using OpenBoard.Core;
using Xunit;

namespace OpenBoard.Core.Tests;

public class OutsideLinkTests
{
    [Fact]
    public void ATaskShowsTheOutsideItemsItIsTiedTo()
    {
        using var temp = new TempStore(seeded: true);
        var model = temp.Model();
        var task = model.Tasks[0];
        Assert.Empty(model.OutsideLinksFor(task.Id));

        // Only connectors make these, so one comes in with a file here.
        var file = JsonNode.Parse(temp.Store.ExportJson())!;
        file["outside_links"]!.AsArray().Add(new JsonObject
        {
            ["id"] = "outside-1", ["task_id"] = task.Id, ["connector"] = "github", ["outside_id"] = "o/r#24",
            ["url"] = "https://github.com/o/r/issues/24", ["created_at"] = 1,
        });
        temp.Store.ImportJson(file.ToJsonString(), ImportMode.Merge);

        var link = Assert.Single(model.OutsideLinksFor(task.Id));
        Assert.Equal(("github", "o/r#24"), (link.Connector, link.OutsideId));
        Assert.Equal("https://github.com/o/r/issues/24", link.WebAddress!.ToString());
        Assert.Empty(model.OutsideLinksFor(model.Tasks[1].Id));
    }

    [Theory]
    [InlineData("")]
    [InlineData("o/r#24")]
    [InlineData("file:///C:/Windows/System32/calc.exe")]
    [InlineData("javascript:alert(1)")]
    public void OnlyWebAddressesOpen(string url) => Assert.Null(new OutsideLink { Url = url }.WebAddress);
}
