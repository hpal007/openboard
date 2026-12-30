using OpenBoard.Core;
using Xunit;

namespace OpenBoard.Core.Tests;

public class OwnedWindowPolicyTests
{
    [Fact]
    public void HidesFromSwitchersOnlyWhenOwnershipAttaches()
    {
        Assert.True(OwnedWindowPolicy.ShouldHideFromSwitchers(ownerAttached: true));
        Assert.False(OwnedWindowPolicy.ShouldHideFromSwitchers(ownerAttached: false));
    }

    [Theory]
    [InlineData(1, 0, true)]
    [InlineData(1, 5, true)]
    [InlineData(0, 0, true)]
    [InlineData(0, 5, false)]
    [InlineData(0, 1400, false)]
    public void InterpretsSetWindowLongPtrResultAndLastError(long previous, int lastError, bool expected)
    {
        Assert.Equal(expected, OwnedWindowPolicy.IsOwnershipAttached((nint)previous, lastError));
    }

    [Theory]
    [InlineData(true, false, true, false, false, true)]
    [InlineData(false, false, true, false, false, false)]
    [InlineData(true, true, true, false, false, false)]
    [InlineData(true, false, false, false, false, false)]
    [InlineData(true, false, true, true, false, false)]
    [InlineData(true, false, true, false, true, false)]
    public void RestoresOwnedWindowOnlyWhenSafe(
        bool wasHidden,
        bool secondaryClosed,
        bool sameInstance,
        bool ownerClosing,
        bool ownerMinimized,
        bool expected)
    {
        Assert.Equal(expected, OwnedWindowPolicy.ShouldRestoreOwnedWindow(
            wasHidden, secondaryClosed, sameInstance, ownerClosing, ownerMinimized));
    }
}
