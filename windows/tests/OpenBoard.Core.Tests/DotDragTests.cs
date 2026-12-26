using OpenBoard.Core;
using Xunit;

namespace OpenBoard.Core.Tests;

public class DotDragTests
{
    private static readonly (double, double)[] Dots = { (0, 32), (38, 32), (76, 32) };

    [Theory]
    [InlineData(100, 104, false)]
    [InlineData(100, 105, true)]
    [InlineData(100, 94, true)]
    public void AShakyClickIsNotADrag(double from, double to, bool drags) => Assert.Equal(drags, DotDrag.Starts(from, to));

    [Theory]
    [InlineData(16, 16, 0)]
    [InlineData(34, 16, 0)]
    [InlineData(36, 16, 1)]
    [InlineData(92, 16, 2)]
    [InlineData(111, 16, 2)]
    [InlineData(112, 16, -1)]
    [InlineData(-4, 16, -1)]
    [InlineData(50, -1, -1)]
    [InlineData(50, 33, -1)]
    public void EveryPointInTheRowBelongsToADot(double x, double y, int expected) =>
        Assert.Equal(expected, DotDrag.Target(Dots, 32, x, y));
}
