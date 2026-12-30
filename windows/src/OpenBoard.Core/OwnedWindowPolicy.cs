namespace OpenBoard.Core;

/// Lifecycle rules for an owned secondary window (Settings) during ownership setup and main-window modal flows.
public static class OwnedWindowPolicy
{
    /// Exclude the secondary window from Alt+Tab/taskbar switchers only when OS ownership actually succeeded.
    public static bool ShouldHideFromSwitchers(bool ownerAttached) => ownerAttached;

    /// Interprets Win32 SetWindowLongPtrW return value paired with GetLastPInvokeError after SetLastError(0).
    public static bool IsOwnershipAttached(nint previousValue, int lastError) =>
        previousValue != nint.Zero || lastError == 0;

    /// Restore a temporarily hidden owned window only when it is still the same open instance and its owner can host it.
    public static bool ShouldRestoreOwnedWindow(
        bool wasHidden,
        bool secondaryClosed,
        bool sameInstance,
        bool ownerClosing,
        bool ownerMinimized) =>
        wasHidden && !secondaryClosed && sameInstance && !ownerClosing && !ownerMinimized;
}
