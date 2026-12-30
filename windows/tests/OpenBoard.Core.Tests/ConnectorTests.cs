using System.Text.Json.Nodes;
using OpenBoard.Core;
using Xunit;

namespace OpenBoard.Core.Tests;

public class ConnectorTests
{
    [Fact]
    public void RunsOneSchedulerAndKeepsProjectSettingsSeparate()
    {
        using var temp = new TempStore(seeded: true);
        using var other = ProjectStore.Open(temp.Path);
        var store = temp.Store;
        var folder = Directory.CreateDirectory(Path.Combine(temp.Folder, "fixture")).FullName;
        File.WriteAllText(Path.Combine(folder, "connector.json"), """
            {"id":"fixture","name":"Fixture","version":"1.0.0","contract":1,
             "run":{"windows":"fixture.cmd","linux":"fixture.cmd","macos":"fixture.cmd"},
             "mode":"manual","permissions":["read"],
             "project_settings":[{"key":"source","label":"Source","type":"text","required":true}]}
            """);
        File.WriteAllText(Path.Combine(folder, "fixture.cmd"), "@echo off\r\necho {\"status\":\"Imported\"}\r\n");
        if (!OperatingSystem.IsWindows())
            File.SetUnixFileMode(Path.Combine(folder, "fixture.cmd"), UnixFileMode.UserRead | UnixFileMode.UserExecute);
        var id = "fixture";
        var projects = store.Projects(false);
        var projectId = projects[0].Id;
        Assert.True(store.Hub("start").GetBoolean());
        try
        {
            Assert.False(other.Hub("start").GetBoolean());
            Assert.Equal(id, store.Hub("inspect", new JsonObject { ["folder"] = folder }).GetProperty("id").GetString());
            store.Hub("add", new JsonObject { ["folder"] = folder });
            Assert.Throws<CoreException>(() => store.Hub("enable", new JsonObject { ["id"] = id, ["project_id"] = projectId, ["enabled"] = true }));
            store.Hub("set", new JsonObject { ["id"] = id, ["project_id"] = projectId, ["key"] = "source", ["value_json"] = "\"demo\"" });
            store.Hub("enable", new JsonObject { ["id"] = id, ["project_id"] = projectId, ["enabled"] = true });
            Assert.True(store.Hub("project", new JsonObject { ["id"] = id, ["project_id"] = projectId }).GetProperty("enabled").GetBoolean());
            Assert.False(store.Hub("project", new JsonObject { ["id"] = id, ["project_id"] = projects[1].Id }).GetProperty("enabled").GetBoolean());
            Assert.Single(store.Hub("list").EnumerateArray());
            if (OperatingSystem.IsWindows())
            {
                store.Hub("run", new JsonObject { ["id"] = id });
                Assert.True(SpinWait.SpinUntil(() =>
                {
                    var last = store.Hub("get", new JsonObject { ["id"] = id }).GetProperty("last_run");
                    return last.ValueKind == System.Text.Json.JsonValueKind.Object
                        && last.GetProperty("status").GetString() == "Imported";
                }, TimeSpan.FromSeconds(10)));
            }
        }
        finally { store.Hub("stop"); }
    }

    [Theory]
    [InlineData("toggle", "true", "true")]
    [InlineData("toggle", "false", "false")]
    [InlineData("number", "10", "10")]
    [InlineData("number", " 2.5 ", "2.5")]
    [InlineData("number", "ten", "\"ten\"")]
    [InlineData("list", "one\r\n\r\n two \r", "[\"one\",\"two\"]")]
    [InlineData("list", "", "[]")]
    [InlineData("mapping", "{\"Open\":\"To Do\"}", "{\"Open\":\"To Do\"}")]
    [InlineData("text", "true", "\"true\"")]
    public void FieldsAreSavedAsTheirKindOfJson(string kind, string text, string json) =>
        Assert.Equal(json, ConnectorField.Json(kind, text));
}
