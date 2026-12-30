using OpenBoard.Core;
using Xunit;
using TaskStatus = OpenBoard.Core.TaskStatus;

namespace OpenBoard.Core.Tests;

public sealed class ModelEqualityTests
{
    [Fact]
    public void CopiesMatchUntilTheirListsChange()
    {
        var projectA = new Project
        {
            Id = "p1",
            Name = "Alpha",
            Notes = "Notes",
            Key = "ALP",
            ThemeColors = new List<string> { "#112233", "#445566" },
            ThemeMode = ThemeMode.Dark,
            ThemeIntensity = 75,
            ThemeGrain = 10,
        };
        var projectB = Json.Copy(projectA);
        Assert.True(projectA.Same(projectB));
        Assert.False(projectA.Same(null));

        projectB.ThemeColors.Add("#778899");
        Assert.False(projectA.Same(projectB));

        var taskA = new TaskItem
        {
            Id = "t1",
            ProjectId = "p1",
            LaneId = "l1",
            Number = 7,
            Title = "Ship release",
            Notes = "Testing",
            Status = TaskStatus.Doing,
            Priority = Priority.High,
            DueDate = "2026-12-31",
            LabelIds = new List<string> { "lbl-1", "lbl-2" },
            Kind = TaskKind.Improvement,
            Agent = "claude",
            AgentSession = AgentSession.Working,
        };
        var taskB = Json.Copy(taskA);
        Assert.True(taskA.Same(taskB));
        Assert.False(taskA.Same(null));

        taskB.LabelIds[1] = "lbl-3";
        Assert.False(taskA.Same(taskB));
    }

    [Fact]
    public void EveryStoredFieldAffectsEquality()
    {
        CheckFields(new Project(), (a, b) => a.Same(b));
        CheckFields(new TaskItem(), (a, b) => a.Same(b));
    }

    // Guard against forgetting a field when the models grow.
    private static void CheckFields<T>(T original, Func<T, T, bool> same) where T : class
    {
        foreach (var field in typeof(T).GetProperties().Where(p => p.CanWrite))
        {
            var copy = Json.Copy(original);
            var type = Nullable.GetUnderlyingType(field.PropertyType) ?? field.PropertyType;
            object value = type == typeof(string) ? "changed"
                : type == typeof(long) ? 1L
                : type == typeof(bool) ? true
                : type == typeof(List<string>) ? new List<string> { "changed" }
                : type.IsEnum ? Enum.GetValues(type).GetValue(1)!
                : throw new InvalidOperationException($"Add a test value for {field.Name}");
            field.SetValue(copy, value);
            Assert.False(Json.Same(original, copy), field.Name);
            Assert.False(same(original, copy), field.Name);
            Assert.False(same(copy, original), field.Name);
        }
    }
}
