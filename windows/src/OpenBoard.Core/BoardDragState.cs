namespace OpenBoard.Core;

public sealed record BoardSwimlaneTarget(SwimlaneGroup Mode, string? ValueId, Priority? PriorityValue);

/// Drop lifecycle for a dragged board card. Commits the resolved drop synchronously on release
/// while the source project is still loaded in AppModel, so switching projects mid-glide never
/// writes against another project's lane cache or silently drops Priority/Module updates.
public sealed class BoardDragSession
{
    public required TaskItem Task { get; init; }
    public string? TargetLaneId { get; set; }
    public BoardSwimlaneTarget? SourceSwimlane { get; init; }
    public BoardSwimlaneTarget? TargetSwimlane { get; set; }
    public IReadOnlyList<string> TargetCellIds { get; set; } = Array.Empty<string>();
    public int Slot { get; set; }
    public bool DroppedOnCollapsed { get; set; }
    public bool Lifted { get; set; }
    public bool Landing { get; private set; }
    public bool Committed { get; private set; }

    /// Marks the card as landing and commits its drop once against the currently loaded project.
    public bool Land(AppModel model, AppSettings settings, bool hasLaneView)
    {
        if (Landing) return false;
        Landing = true;
        Committed = CommitDrop(model, settings, hasLaneView);
        return true;
    }

    /// Idempotent completion hook after the visual landing glide ends.
    public void Finish() { }

    /// Called when another project opens or the board unloads.
    /// A held card (Landing == false) cancels without writing; a released card already committed in Land().
    public void LeaveProject() { }

    private bool CommitDrop(AppModel model, AppSettings settings, bool hasLaneView)
    {
        var task = Task;
        if (TargetLaneId is not { } laneId || model.Lanes.FirstOrDefault(lane => lane.Id == laneId) is not { } lane)
            return false;
        if (TargetSwimlane is { } row)
        {
            return model.MoveTaskInSwimlane(
                task,
                lane,
                TargetCellIds,
                Slot,
                row.Mode,
                row.PriorityValue,
                SourceSwimlane?.ValueId,
                row.ValueId,
                collapsedTarget: DroppedOnCollapsed);
        }
        if (!hasLaneView) return false;
        var others = model.TasksIn(lane).Where(item => item.Id != task.Id).ToList();
        var visible = model.VisibleTasks(lane, settings.Choice(SettingKey.DoneWindow, DoneWindow.Month).CutoffMillis())
            .Where(item => item.Id != task.Id).ToList();
        var clampedSlot = Math.Max(Slot, 0);
        var index = clampedSlot >= visible.Count ? others.Count : others.FindIndex(item => item.Id == visible[clampedSlot].Id);
        if (index < 0) return false;
        var unchanged = lane.Id == task.LaneId && model.TasksIn(lane).ToList().FindIndex(item => item.Id == task.Id) == index;
        if (unchanged) return false;
        model.MoveTask(task.Id, lane, index);
        return true;
    }
}
