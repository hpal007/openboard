namespace OpenBoard.Core;

/// What to suggest when the data file won't open.
public static class Recovery
{
    public static string Hint(string error)
    {
        bool Says(string text) => error.Contains(text, StringComparison.OrdinalIgnoreCase);
        if (Says("file is not a database") || Says("malformed"))
            return L10n.Get("Recovery_HintNotDatabase");
        if (Says("is locked") || Says("being used by another process"))
            return L10n.Get("Recovery_HintLocked");
        return L10n.Get("Recovery_HintAccess");
    }
}
