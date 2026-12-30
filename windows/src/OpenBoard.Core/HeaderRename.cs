namespace OpenBoard.Core;

public readonly record struct HeaderRenameOutcome(bool ShouldRename, string? NewName, bool ShouldRedraw)
{
    public static HeaderRenameOutcome None => new(false, null, false);
}

/// Generation-tracked inline project-name editing in the page header.
public sealed class HeaderRenameState
{
    public long Generation { get; private set; }
    public bool IsRenaming { get; private set; }
    public string? ProjectId { get; private set; }
    public string? OriginalName { get; private set; }

    public long Begin(string projectId, string currentName)
    {
        Generation++;
        IsRenaming = true;
        ProjectId = projectId;
        OriginalName = currentName;
        return Generation;
    }

    public bool IsActive(long generation, string projectId) =>
        IsRenaming && generation == Generation && ProjectId == projectId;

    public HeaderRenameOutcome Commit(long generation, string projectId, string draft, bool redraw = true)
    {
        if (!IsActive(generation, projectId)) return HeaderRenameOutcome.None;
        return FinishCommit(draft, redraw);
    }

    public HeaderRenameOutcome Cancel(long generation, string projectId)
    {
        if (!IsActive(generation, projectId)) return HeaderRenameOutcome.None;
        Reset();
        return new HeaderRenameOutcome(false, null, true);
    }

    public HeaderRenameOutcome OnLostFocus(long generation, string projectId, string draft) =>
        Commit(generation, projectId, draft, redraw: true);

    public HeaderRenameOutcome OnLeavePage(string draft)
    {
        if (!IsRenaming) return HeaderRenameOutcome.None;
        return FinishCommit(draft, redraw: false);
    }

    private HeaderRenameOutcome FinishCommit(string draft, bool redraw)
    {
        var original = OriginalName;
        Reset();
        var trimmed = draft.Trim();
        if (trimmed.Length > 0 && trimmed != original) return new HeaderRenameOutcome(true, trimmed, false);
        return new HeaderRenameOutcome(false, null, redraw);
    }

    private void Reset()
    {
        Generation++;
        IsRenaming = false;
        ProjectId = null;
        OriginalName = null;
    }
}
