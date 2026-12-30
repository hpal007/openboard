using System.Diagnostics;
using System.Numerics;
using Microsoft.UI.Composition;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;
using OpenBoard.Core;
using Windows.UI.ViewManagement;

namespace OpenBoard.App;

internal static class Motion
{
    private static readonly UISettings Settings = new();
    private static readonly AccessibilitySettings Accessibility = new();

    public static bool Enabled => Settings.AnimationsEnabled && !Accessibility.HighContrast;
    public static double EaseOut(double progress) => 1 - Math.Pow(1 - progress, 3);

    public static double SpringValue(double seconds, double response = 0.32, double damping = 0.84)
    {
        if (seconds <= 0) return 0;
        var omega = 2 * Math.PI / Math.Max(0.05, response);
        var zeta = Math.Clamp(damping, 0.2, 1.0);
        if (zeta >= 0.999)
        {
            return 1 - Math.Exp(-omega * seconds) * (1 + omega * seconds);
        }
        var wd = omega * Math.Sqrt(1 - zeta * zeta);
        var decay = Math.Exp(-zeta * omega * seconds);
        return 1 - decay * (Math.Cos(wd * seconds) + (zeta / Math.Sqrt(1 - zeta * zeta)) * Math.Sin(wd * seconds));
    }

    public static void Reveal(UIElement element, float x = 0, float y = 8, int milliseconds = 120)
    {
        if (!Enabled) return;
        var compositor = CompositionTarget.GetCompositorForCurrentThread();
        var duration = TimeSpan.FromMilliseconds(milliseconds);
        var easing = compositor.CreateCubicBezierEasingFunction(new Vector2(0.16f, 0.88f), new Vector2(0.22f, 1f));
        var fade = compositor.CreateScalarKeyFrameAnimation();
        fade.InsertKeyFrame(0, 0);
        fade.InsertKeyFrame(1, (float)element.Opacity, easing);
        fade.Duration = duration;
        fade.Target = "Opacity";
        element.StartAnimation(fade);
        var slide = Spring(compositor, "Translation", element.Translation, damping: 0.92f, periodMs: 50);
        slide.InitialValue = element.Translation + new Vector3(x, y, 0);
        element.StartAnimation(slide);
    }

    /// Subtle compositor spring entrance for floating overlays (Search Palette): scale 0.972->1, slide y -8->0, opacity 0->1.
    public static void OverlayIn(FrameworkElement panel, UIElement scrim)
    {
        if (!Enabled)
        {
            panel.Opacity = 1;
            panel.Scale = Vector3.One;
            panel.Translation = new Vector3(0, 0, panel.Translation.Z);
            scrim.Opacity = 1;
            return;
        }
        var compositor = CompositionTarget.GetCompositorForCurrentThread();
        var easing = compositor.CreateCubicBezierEasingFunction(new Vector2(0.16f, 0.88f), new Vector2(0.22f, 1f));
        var width = panel.ActualWidth > 0 ? (float)panel.ActualWidth : (float)panel.Width;
        var height = panel.ActualHeight > 0 ? (float)panel.ActualHeight : 220f;
        panel.CenterPoint = new Vector3(width / 2f, Math.Min(height * 0.25f, 80f), 0);
        panel.Opacity = 1;
        panel.Scale = Vector3.One;
        scrim.Opacity = 1;

        var scrimFade = compositor.CreateScalarKeyFrameAnimation();
        scrimFade.Target = "Opacity";
        scrimFade.InsertKeyFrame(0, 0);
        scrimFade.InsertKeyFrame(1, 1, easing);
        scrimFade.Duration = TimeSpan.FromMilliseconds(140);
        scrim.StartAnimation(scrimFade);

        var panelFade = compositor.CreateScalarKeyFrameAnimation();
        panelFade.Target = "Opacity";
        panelFade.InsertKeyFrame(0, 0);
        panelFade.InsertKeyFrame(1, 1, easing);
        panelFade.Duration = TimeSpan.FromMilliseconds(130);
        panel.StartAnimation(panelFade);

        var scale = Spring(compositor, "Scale", Vector3.One, damping: 0.88f, periodMs: 48);
        scale.InitialValue = new Vector3(0.972f, 0.972f, 1f);
        panel.StartAnimation(scale);

        var rest = new Vector3(0, 0, panel.Translation.Z);
        var slide = Spring(compositor, "Translation", rest, damping: 0.90f, periodMs: 48);
        slide.InitialValue = rest + new Vector3(0, -8f, 0);
        panel.StartAnimation(slide);
    }

    /// Crisp compositor exit for floating overlays; invokes <paramref name="completed"/> once the short fade finishes.
    public static void OverlayOut(FrameworkElement panel, UIElement scrim, Action completed)
    {
        if (!Enabled)
        {
            completed();
            return;
        }
        var compositor = CompositionTarget.GetCompositorForCurrentThread();
        var easing = compositor.CreateCubicBezierEasingFunction(new Vector2(0.4f, 0f), new Vector2(1f, 1f));
        var duration = TimeSpan.FromMilliseconds(105);
        var width = panel.ActualWidth > 0 ? (float)panel.ActualWidth : (float)panel.Width;
        var height = panel.ActualHeight > 0 ? (float)panel.ActualHeight : 220f;
        panel.CenterPoint = new Vector3(width / 2f, Math.Min(height * 0.25f, 80f), 0);

        var batch = compositor.CreateScopedBatch(CompositionBatchTypes.Animation);
        var scrimFade = compositor.CreateScalarKeyFrameAnimation();
        scrimFade.Target = "Opacity";
        scrimFade.InsertKeyFrame(1, 0, easing);
        scrimFade.Duration = duration;
        scrim.StartAnimation(scrimFade);

        var panelFade = compositor.CreateScalarKeyFrameAnimation();
        panelFade.Target = "Opacity";
        panelFade.InsertKeyFrame(1, 0, easing);
        panelFade.Duration = duration;
        panel.StartAnimation(panelFade);

        var scale = compositor.CreateVector3KeyFrameAnimation();
        scale.Target = "Scale";
        scale.InsertKeyFrame(1, new Vector3(0.985f, 0.985f, 1f), easing);
        scale.Duration = duration;
        panel.StartAnimation(scale);

        var rest = new Vector3(0, 0, panel.Translation.Z);
        var slide = compositor.CreateVector3KeyFrameAnimation();
        slide.Target = "Translation";
        slide.InsertKeyFrame(1, rest + new Vector3(0, -4f, 0), easing);
        slide.Duration = duration;
        panel.StartAnimation(slide);

        batch.Completed += (_, _) => completed();
        batch.End();
    }

    public static void RevealStaggered(UIElement element, float y, int delayMilliseconds, int durationMilliseconds, float initialScale = 1f)
    {
        if (!Enabled) return;
        var compositor = CompositionTarget.GetCompositorForCurrentThread();
        var delay = TimeSpan.FromMilliseconds(delayMilliseconds);
        var duration = TimeSpan.FromMilliseconds(durationMilliseconds);
        var easing = compositor.CreateCubicBezierEasingFunction(new Vector2(0.16f, 1f), new Vector2(0.3f, 1f));

        var fade = compositor.CreateScalarKeyFrameAnimation();
        fade.Target = "Opacity";
        fade.DelayTime = delay;
        fade.DelayBehavior = AnimationDelayBehavior.SetInitialValueBeforeDelay;
        fade.Duration = duration;
        fade.InsertKeyFrame(0f, 0f);
        fade.InsertKeyFrame(1f, (float)element.Opacity, easing);
        element.StartAnimation(fade);

        if (y != 0f)
        {
            var slide = compositor.CreateVector3KeyFrameAnimation();
            slide.Target = "Translation";
            slide.DelayTime = delay;
            slide.DelayBehavior = AnimationDelayBehavior.SetInitialValueBeforeDelay;
            slide.Duration = duration;
            slide.InsertKeyFrame(0f, element.Translation + new Vector3(0f, y, 0f));
            slide.InsertKeyFrame(1f, element.Translation, easing);
            element.StartAnimation(slide);
        }

        if (Math.Abs(initialScale - 1f) > 0.001f)
        {
            if (element is FrameworkElement fe)
            {
                var cx = (float)(fe.ActualWidth > 0 ? fe.ActualWidth / 2 : fe.Width / 2);
                var cy = (float)(fe.ActualHeight > 0 ? fe.ActualHeight / 2 : fe.Height / 2);
                if (!float.IsNaN(cx) && !float.IsNaN(cy)) fe.CenterPoint = new Vector3(cx, cy, 0f);
            }
            var scale = compositor.CreateVector3KeyFrameAnimation();
            scale.Target = "Scale";
            scale.DelayTime = delay;
            scale.DelayBehavior = AnimationDelayBehavior.SetInitialValueBeforeDelay;
            scale.Duration = duration;
            scale.InsertKeyFrame(0f, new Vector3(initialScale, initialScale, 1f));
            scale.InsertKeyFrame(1f, Vector3.One, easing);
            element.StartAnimation(scale);
        }
    }

    public static void Nudge(UIElement element, float x = 0, float y = 0)
    {
        if (!Enabled) return;
        var compositor = CompositionTarget.GetCompositorForCurrentThread();
        var slide = Spring(compositor, "Translation", element.Translation, damping: 0.92f, periodMs: 48);
        slide.InitialValue = element.Translation + new Vector3(x, y, 0);
        element.StartAnimation(slide);
    }

    public static void Scale(FrameworkElement element, float size)
    {
        if (!Enabled) return;
        element.CenterPoint = new Vector3((float)element.ActualWidth / 2, (float)element.ActualHeight / 2, 0);
        var compositor = CompositionTarget.GetCompositorForCurrentThread();
        element.StartAnimation(Spring(compositor, "Scale", new Vector3(size, size, 1), damping: 0.86f, periodMs: 48));
    }

    private static SpringVector3NaturalMotionAnimation Spring(
        Compositor compositor, string target, Vector3 final, float damping = 0.88f, int periodMs = 50)
    {
        var spring = compositor.CreateSpringVector3Animation();
        spring.Target = target;
        spring.FinalValue = final;
        spring.DampingRatio = damping;
        spring.Period = TimeSpan.FromMilliseconds(periodMs);
        return spring;
    }
}

/// Reversible, velocity-preserving spring driver tied to display refresh; detaches cleanly on settle (zero idle CPU).
internal sealed class SpringAnimation
{
    private SpringState state;
    private SpringParameters parameters = SpringParameters.Panel;
    private EventHandler<object>? rendering;
    private Action<double>? onUpdate;
    private Action? onCompleted;
    private long lastTick;

    public SpringAnimation(double initialValue = 0) => state = new SpringState(initialValue);

    public bool IsRunning => rendering is not null;
    public double Value => state.Position;
    public double Velocity => state.Velocity;
    public double Target => state.Target;

    public void Snap(double value)
    {
        Stop();
        state.Snap(value);
    }

    public void AnimateTo(
        double target,
        SpringParameters spring,
        Action<double> update,
        Action? completed = null,
        double? initialVelocity = null)
    {
        parameters = spring;
        onUpdate = update;
        onCompleted = completed;

        if (!Motion.Enabled)
        {
            Stop();
            state.Snap(target);
            update(target);
            completed?.Invoke();
            return;
        }

        state.SetTarget(target, initialVelocity);
        if (state.IsSettled(parameters))
        {
            Stop();
            state.Snap(target);
            update(target);
            completed?.Invoke();
            return;
        }

        if (rendering is not null) return;

        lastTick = Stopwatch.GetTimestamp();
        rendering = OnRendering;
        CompositionTarget.Rendering += rendering;
    }

    private void OnRendering(object? sender, object e)
    {
        var now = Stopwatch.GetTimestamp();
        var dt = (now - lastTick) / (double)Stopwatch.Frequency;
        lastTick = now;

        var settled = state.Step(dt, parameters);
        var update = onUpdate;
        var done = onCompleted;
        if (settled) Stop();
        update?.Invoke(state.Position);
        if (settled) done?.Invoke();
    }

    public void Stop()
    {
        if (rendering is not null)
        {
            CompositionTarget.Rendering -= rendering;
            rendering = null;
        }
        onUpdate = null;
        onCompleted = null;
    }
}

internal sealed class FrameAnimation
{
    private EventHandler<object>? rendering;

    public bool IsRunning => rendering is not null;

    public void Start(int milliseconds, Action<double> update, Action? completed = null)
    {
        Stop();
        if (!Motion.Enabled)
        {
            update(1);
            completed?.Invoke();
            return;
        }

        var clock = Stopwatch.StartNew();
        rendering = (_, _) =>
        {
            var progress = Math.Min(1, clock.Elapsed.TotalMilliseconds / milliseconds);
            update(Motion.EaseOut(progress));
            if (progress < 1) return;
            Stop();
            completed?.Invoke();
        };
        CompositionTarget.Rendering += rendering;
    }

    public void StartSpring(Action<double> update, Action? completed = null, double response = 0.32, double damping = 0.84)
    {
        Stop();
        if (!Motion.Enabled)
        {
            update(1);
            completed?.Invoke();
            return;
        }

        var settleSeconds = Math.Max(0.28, response * 1.35);
        var clock = Stopwatch.StartNew();
        rendering = (_, _) =>
        {
            var elapsed = clock.Elapsed.TotalSeconds;
            if (elapsed >= settleSeconds)
            {
                update(1);
                Stop();
                completed?.Invoke();
                return;
            }
            update(Motion.SpringValue(elapsed, response, damping));
        };
        CompositionTarget.Rendering += rendering;
    }

    public void Stop()
    {
        if (rendering is null) return;
        CompositionTarget.Rendering -= rendering;
        rendering = null;
    }
}
