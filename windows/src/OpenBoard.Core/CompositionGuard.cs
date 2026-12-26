namespace OpenBoard.Core;

/// Tracks uncommitted IME composition so Enter and Escape stay with the input method.
public sealed class CompositionGuard
{
    public bool IsComposing { get; private set; }

    public void Begin() => IsComposing = true;

    public bool End()
    {
        if (!IsComposing) return false;
        IsComposing = false;
        return true;
    }

    public bool LoseFocus() => End();

    public static bool ShouldSuppressKey(bool isComposing, bool isEnterOrEscape) => isComposing && isEnterOrEscape;
}
