using OpenBoard.Core;
using Xunit;

namespace OpenBoard.Core.Tests;

public class WeekBoundaryTests
{
    [Theory]
    [InlineData(DayOfWeek.Saturday, "2027-01-01")]
    [InlineData(DayOfWeek.Sunday, "2026-12-26")]
    [InlineData(DayOfWeek.Monday, "2026-12-27")]
    public void WeekEndsBeforeRegionalFirstDay(DayOfWeek start, string expected) =>
        Assert.Equal(expected, Day.EndOfWeek(new DateTime(2026, 12, 26), start));
}
