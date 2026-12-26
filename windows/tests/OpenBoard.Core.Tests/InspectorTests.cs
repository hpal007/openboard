using OpenBoard.Core;
using Xunit;

namespace OpenBoard.Core.Tests;

public class InspectorTests
{
    [Theory]
    [InlineData(250, 1000, Inspector.MinWidth)]
    [InlineData(540, 900, 500)]
    [InlineData(540, 600, Inspector.MinWidth)]
    [InlineData(540, 1100, 540)]
    public void WidthLeavesSpaceForTheBoard(double preferred, double available, double expected) =>
        Assert.Equal(expected, Inspector.Width(preferred, available));
}
