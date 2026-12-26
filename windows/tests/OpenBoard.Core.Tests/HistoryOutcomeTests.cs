using OpenBoard.Core;
using Xunit;

namespace OpenBoard.Core.Tests;

public class HistoryOutcomeTests
{
    [Theory]
    [InlineData("applied", "Synced")]
    [InlineData("older", "Not applied: a newer edit won")]
    [InlineData("refused", "Refused")]
    [InlineData("renumbered", "Renumbered")]
    [InlineData("", null)]
    [InlineData("something new", null)]
    public void HistorySaysWhatBecameOfAChangeFromElsewhere(string outcome, string? text) =>
        Assert.Equal(text, new TaskChange { Outcome = outcome }.OutcomeText);
}
