using OpenBoard.Core;
using Xunit;

namespace OpenBoard.Core.Tests;

public class OutsideClickTests
{
    [Theory]
    [InlineData(-1, 50, true)]
    [InlineData(401, 50, true)]
    [InlineData(200, -1, true)]
    [InlineData(200, 301, true)]
    [InlineData(200, 150, false)]
    [InlineData(0, 0, false)]
    [InlineData(400, 300, false)]
    public void OnlyAClickBesideTheCardCloses(double x, double y, bool closes) =>
        Assert.Equal(closes, OutsideClick.Closes(true, false, x, y, 400, 300, null));

    [Fact]
    public void TheSettingAnOpenMenuAndUnsavedTextKeepItOpen()
    {
        Assert.False(OutsideClick.Closes(false, false, -1, 0, 400, 300, null));
        Assert.False(OutsideClick.Closes(true, true, -1, 0, 400, 300, null));
        Assert.False(OutsideClick.Closes(true, false, -1, 0, 400, 300, () => false));
        Assert.True(OutsideClick.Closes(true, false, -1, 0, 400, 300, () => true));
    }

    [Fact]
    public void AClickInsideNeverAsksAboutUnsavedText() =>
        Assert.False(OutsideClick.Closes(true, false, 10, 10, 400, 300, () => throw new InvalidOperationException()));

    [Fact]
    public void SessionHandlesZeroTimestampDeduplicatesSamePointerAndBlocksDoubleClose()
    {
        var session = new OutsideClickSession();
        var checks = 0;

        // First press with timestamp 0 must still be evaluated (not skipped as default sentinel).
        Assert.True(session.TryDismiss(1, 0, true, false, -10, 10, 400, 300, () => { checks++; return true; }));
        Assert.Equal(1, checks);

        // Duplicate delivery of the same pointer/timestamp or a second press while closing must not fire again.
        Assert.False(session.TryDismiss(1, 0, true, false, -10, 10, 400, 300, () => { checks++; return true; }));
        Assert.False(session.TryDismiss(2, 100, true, false, -10, 10, 400, 300, () => { checks++; return true; }));
        Assert.Equal(1, checks);

        // Reset allows a reopened dialog to handle outside clicks again.
        session.Reset();
        Assert.False(session.TryDismiss(1, 50, true, true, -10, 10, 400, 300, null));
        // Distinct pointer ID at the same timestamp is evaluated independently.
        Assert.True(session.TryDismiss(2, 50, true, false, -10, 10, 400, 300, null));
    }
}
