using OpenBoard.Core;
using Xunit;

namespace OpenBoard.Core.Tests;

public class CompositionGuardTests
{
    [Fact]
    public void SuppressesEnterAndEscapeOnlyWhileComposing()
    {
        var guard = new CompositionGuard();
        Assert.False(guard.IsComposing);
        Assert.False(CompositionGuard.ShouldSuppressKey(guard.IsComposing, isEnterOrEscape: true));

        guard.Begin();
        Assert.True(guard.IsComposing);
        Assert.True(CompositionGuard.ShouldSuppressKey(guard.IsComposing, isEnterOrEscape: true));
        Assert.False(CompositionGuard.ShouldSuppressKey(guard.IsComposing, isEnterOrEscape: false));

        Assert.True(guard.End());
        Assert.False(guard.IsComposing);
        Assert.False(CompositionGuard.ShouldSuppressKey(guard.IsComposing, isEnterOrEscape: true));
    }

    [Fact]
    public void CompletionFiresOnceAcrossEndAndLostFocus()
    {
        var guard = new CompositionGuard();
        guard.Begin();
        Assert.True(guard.End());
        Assert.False(guard.LoseFocus());

        guard.Begin();
        Assert.True(guard.LoseFocus());
        Assert.False(guard.End());
    }
}
