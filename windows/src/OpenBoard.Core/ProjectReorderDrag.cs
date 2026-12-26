namespace OpenBoard.Core;

/// Payload encoding, session tracking, and drop validation for drag-reordering projects in Manage Projects.
public static class ProjectReorderDrag
{
    public const string PayloadPrefix = "project:";

    public static string Encode(string projectId) => PayloadPrefix + projectId;

    public static bool CanAccept(string? draggingProjectId, string targetProjectId, bool hasText) =>
        draggingProjectId is not null && draggingProjectId != targetProjectId && hasText;

    public static string? TryResolveSource(string? draggingProjectId, string targetProjectId, string? payload)
    {
        if (draggingProjectId is null || payload is null || !payload.StartsWith(PayloadPrefix, StringComparison.Ordinal))
            return null;
        var sourceId = payload[PayloadPrefix.Length..];
        if (sourceId.Length == 0 || sourceId != draggingProjectId || sourceId == targetProjectId)
            return null;
        return sourceId;
    }

    /// Resolves both source ID and the live destination index among active (non-archived) projects at drop time.
    public static (string SourceId, int TargetIndex)? TryResolveDrop(
        IReadOnlyList<Project> allProjects,
        string? draggingProjectId,
        string targetProjectId,
        string? payload)
    {
        if (TryResolveSource(draggingProjectId, targetProjectId, payload) is not { } sourceId) return null;
        var sourceIndex = -1;
        var targetIndex = -1;
        var activeIndex = 0;
        for (var i = 0; i < allProjects.Count; i++)
        {
            var project = allProjects[i];
            if (project.Archived) continue;
            if (project.Id == sourceId) sourceIndex = activeIndex;
            if (project.Id == targetProjectId) targetIndex = activeIndex;
            activeIndex++;
        }
        if (sourceIndex < 0 || targetIndex < 0 || sourceIndex == targetIndex) return null;
        return (sourceId, targetIndex);
    }
}

/// Generation-tracked drag session so stale async drop completions cannot mutate a closed or rebuilt dialog.
public sealed class ProjectReorderSession
{
    public long Generation { get; private set; }
    public string? DraggingProjectId { get; private set; }
    public bool IsClosed { get; private set; }

    public long BeginDrag(string projectId)
    {
        if (IsClosed) return 0;
        Generation++;
        DraggingProjectId = projectId;
        return Generation;
    }

    public bool CanAccept(string targetProjectId, bool hasText) =>
        !IsClosed && ProjectReorderDrag.CanAccept(DraggingProjectId, targetProjectId, hasText);

    public (long Generation, string? DraggingId) CaptureForDrop() => (Generation, DraggingProjectId);

    public bool IsCurrent(long generation) => !IsClosed && generation > 0 && generation == Generation;

    public void EndDrag(long generation)
    {
        if (generation == Generation) DraggingProjectId = null;
    }

    public void Invalidate()
    {
        Generation++;
        DraggingProjectId = null;
    }

    public void Close()
    {
        IsClosed = true;
        Invalidate();
    }
}
