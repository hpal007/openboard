namespace OpenBoard.Core;

/// What to suggest when the data file won't open.
public static class Recovery
{
    public static string Hint(string error)
    {
        bool Says(string text) => error.Contains(text, StringComparison.OrdinalIgnoreCase);
        if (Says("file is not a database") || Says("malformed"))
            return "OpenBoard can’t read this file as a database. Check that you have the right file or look for a recent backup.";
        if (Says("is locked") || Says("being used by another process"))
            return "Another program is using the data file. Close it, then try again.";
        return "Check that the data file is available and you have permission to open it, then try again.";
    }
}
