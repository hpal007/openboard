using OpenBoard.Core;
using Xunit;

namespace OpenBoard.Core.Tests;

public class SpringPhysicsTests
{
    [Fact]
    public void PanelSpringSettlesCrisplyWithoutRubberyOvershoot()
    {
        var spring = new SpringState(0);
        spring.SetTarget(356);
        double maxPos = 0;
        var steps = 0;
        var settled = false;
        for (var i = 0; i < 60; i++)
        {
            settled = spring.Step(1.0 / 60.0, SpringParameters.Panel);
            maxPos = Math.Max(maxPos, spring.Position);
            steps++;
            if (settled) break;
        }

        Assert.True(settled, $"Panel spring should settle within 1s (pos={spring.Position}, vel={spring.Velocity})");
        Assert.Equal(356, spring.Position);
        Assert.Equal(0, spring.Velocity);
        // Near-critically damped (0.94): virtually no overshoot (< 1% of travel)
        Assert.True(maxPos <= 356 * 1.01, $"Overshoot too large: {maxPos}");
        // Snappy: settles well under 500ms (~15-30 frames at 60Hz)
        Assert.InRange(steps, 10, 35);
    }

    [Fact]
    public void RetargetingMidFlightPreservesPositionAndReversesSmoothly()
    {
        var spring = new SpringState(0);
        spring.SetTarget(250);
        // Advance 5 frames (~83ms) so the panel is moving quickly toward 250
        for (var i = 0; i < 5; i++) spring.Step(1.0 / 60.0, SpringParameters.Panel);

        var posBefore = spring.Position;
        var velBefore = spring.Velocity;
        Assert.True(posBefore > 50 && posBefore < 240);
        Assert.True(velBefore > 100);

        // User reverses mid-flight back to 0
        spring.SetTarget(0);
        Assert.Equal(posBefore, spring.Position);
        Assert.Equal(velBefore, spring.Velocity);

        // Next frame decelerates smoothly rather than teleporting backward
        spring.Step(1.0 / 60.0, SpringParameters.Panel);
        Assert.True(spring.Velocity < velBefore);
        Assert.True(Math.Abs(spring.Position - posBefore) < 35);

        // Settles cleanly at 0
        var settled = false;
        for (var i = 0; i < 60; i++)
        {
            settled = spring.Step(1.0 / 60.0, SpringParameters.Panel);
            if (settled) break;
        }
        Assert.True(settled);
        Assert.Equal(0, spring.Position);
    }

    [Fact]
    public void FlickVelocityCarriesMomentumIntoSnappySpring()
    {
        var slow = new SpringState(-80);
        slow.SetTarget(-250, initialVelocity: 0);
        slow.Step(1.0 / 60.0, SpringParameters.Snappy);

        var flick = new SpringState(-80);
        flick.SetTarget(-250, initialVelocity: -1200);
        flick.Step(1.0 / 60.0, SpringParameters.Snappy);

        // Flick carries momentum further toward -250 on the first frame
        Assert.True(flick.Position < slow.Position);
    }

    [Fact]
    public void LargeFrameDeltaIsClampedAndRemainsStable()
    {
        var spring = new SpringState(0);
        spring.SetTarget(300);
        spring.Step(5.0, SpringParameters.Panel); // 5-second pause
        Assert.False(double.IsNaN(spring.Position));
        Assert.False(double.IsInfinity(spring.Position));
        Assert.InRange(spring.Position, 0, 320);
    }

    [Fact]
    public void OverdampedAndCriticallyDampedSpringsConverge()
    {
        foreach (var zeta in new[] { 1.0, 1.3 })
        {
            var p = new SpringParameters(400, zeta);
            var spring = new SpringState(0);
            spring.SetTarget(200);
            var settled = false;
            for (var i = 0; i < 90; i++)
            {
                settled = spring.Step(1.0 / 60.0, p);
                Assert.True(spring.Position <= 200.01, $"Zeta={zeta} overshot to {spring.Position}");
                if (settled) break;
            }
            Assert.True(settled);
            Assert.Equal(200, spring.Position);
        }
    }
}
