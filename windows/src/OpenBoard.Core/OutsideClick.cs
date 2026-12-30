namespace OpenBoard.Core;

/// Whether a click closes the dialog it lands beside.
public static class OutsideClick
{
    /// x and y are the click measured from the dialog card's top left corner.
    public static bool Closes(bool turnedOn, bool menuIsOpen, double x, double y, double width, double height, Func<bool>? canDismiss)
    {
        // With a menu open over the dialog, the click only closes the menu.
        if (!turnedOn || menuIsOpen) return false;
        if (x >= 0 && y >= 0 && x <= width && y <= height) return false;
        return canDismiss?.Invoke() ?? true;
    }
}

/// Per-dialog backdrop click deduplication and closing guard across hooked WinUI pointer targets.
public sealed class OutsideClickSession
{
    private (uint PointerId, ulong Timestamp)? lastDecided;
    private bool closing;

    public void Reset()
    {
        lastDecided = null;
        closing = false;
    }

    public bool TryDismiss(
        uint pointerId,
        ulong timestamp,
        bool turnedOn,
        bool menuIsOpen,
        double x,
        double y,
        double width,
        double height,
        Func<bool>? canDismiss)
    {
        if (closing) return false;
        var key = (pointerId, timestamp);
        if (lastDecided == key) return false;
        lastDecided = key;
        if (!OutsideClick.Closes(turnedOn, menuIsOpen, x, y, width, height, canDismiss)) return false;
        closing = true;
        return true;
    }
}
