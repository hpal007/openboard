namespace OpenBoard.Core;

/// Parameters for a damped harmonic oscillator used in UI panel and pager transitions.
public readonly record struct SpringParameters(
    double Stiffness,
    double DampingRatio,
    double PositionTolerance = 0.25,
    double VelocityTolerance = 2.0)
{
    /// Crisp, near-critically damped spring for structural panels (sidebar, inspector).
    public static readonly SpringParameters Panel = new(Stiffness: 420, DampingRatio: 0.94);

    /// Faster tactile spring for edge peek and project pager transitions.
    public static readonly SpringParameters Snappy = new(Stiffness: 520, DampingRatio: 0.92);
}

/// Analytical 1D damped spring integrator that preserves continuous position and velocity across retargets.
public struct SpringState
{
    public double Position { get; private set; }
    public double Velocity { get; private set; }
    public double Target { get; private set; }

    public SpringState(double initialPosition)
    {
        Position = initialPosition;
        Target = initialPosition;
        Velocity = 0;
    }

    public bool IsSettled(SpringParameters p) =>
        Math.Abs(Position - Target) <= p.PositionTolerance &&
        Math.Abs(Velocity) <= p.VelocityTolerance;

    public void Snap(double position)
    {
        Position = position;
        Target = position;
        Velocity = 0;
    }

    public void SetTarget(double target, double? initialVelocity = null)
    {
        Target = target;
        if (initialVelocity is { } v) Velocity = v;
    }

    /// Advances the spring analytically by <paramref name="deltaSeconds"/> and returns whether it has settled.
    public bool Step(double deltaSeconds, SpringParameters p)
    {
        if (IsSettled(p))
        {
            Position = Target;
            Velocity = 0;
            return true;
        }

        // Clamp large frame pauses so a stutter never injects explosive energy.
        var dt = Math.Clamp(deltaSeconds, 0.0, 0.05);
        if (dt <= 0) return false;

        var omega = Math.Sqrt(Math.Max(1.0, p.Stiffness));
        var zeta = Math.Max(0.1, p.DampingRatio);
        var x0 = Position - Target;
        var v0 = Velocity;

        double x, v;
        if (zeta < 1.0 - 1e-4)
        {
            // Underdamped
            var omegaD = omega * Math.Sqrt(1.0 - zeta * zeta);
            var decay = Math.Exp(-zeta * omega * dt);
            var cos = Math.Cos(omegaD * dt);
            var sin = Math.Sin(omegaD * dt);
            var b = (v0 + zeta * omega * x0) / omegaD;
            x = decay * (x0 * cos + b * sin);
            v = decay * ((-zeta * omega * x0 + omegaD * b) * cos + (-zeta * omega * b - omegaD * x0) * sin);
        }
        else if (zeta > 1.0 + 1e-4)
        {
            // Overdamped
            var root = omega * Math.Sqrt(zeta * zeta - 1.0);
            var r1 = -omega * zeta + root;
            var r2 = -omega * zeta - root;
            var c1 = (v0 - r2 * x0) / (r1 - r2);
            var c2 = x0 - c1;
            var e1 = Math.Exp(r1 * dt);
            var e2 = Math.Exp(r2 * dt);
            x = c1 * e1 + c2 * e2;
            v = c1 * r1 * e1 + c2 * r2 * e2;
        }
        else
        {
            // Critically damped
            var decay = Math.Exp(-omega * dt);
            var b = v0 + omega * x0;
            x = decay * (x0 + b * dt);
            v = decay * (b - omega * (x0 + b * dt));
        }

        Position = Target + x;
        Velocity = v;

        if (IsSettled(p))
        {
            Position = Target;
            Velocity = 0;
            return true;
        }
        return false;
    }
}
