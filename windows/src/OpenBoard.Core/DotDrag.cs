namespace OpenBoard.Core;

/// Dragging a project's dot along the sidebar's bottom bar.
public static class DotDrag
{
    /// A press that moves less than this is still a click.
    public const double Threshold = 5;
    /// Half the gap between two dots, so there is no dead spot between them.
    public const double Reach = 3;

    public static bool Starts(double from, double to) => Math.Abs(to - from) >= Threshold;

    /// The dot under the pointer, or -1 when it's beside them all. x and y are measured from the row's corner.
    public static int Target(IReadOnlyList<(double Left, double Width)> dots, double height, double x, double y)
    {
        if (y < 0 || y > height) return -1;
        for (var index = 0; index < dots.Count; index++)
        {
            if (x >= dots[index].Left - Reach && x <= dots[index].Left + dots[index].Width + Reach) return index;
        }
        return -1;
    }
}
