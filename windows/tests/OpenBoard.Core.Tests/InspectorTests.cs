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

    [Theory]
    [InlineData(34, 500, 800, 334)]
    [InlineData(334, 800, 800, 334)]
    [InlineData(334, 860, 800, 274)]
    [InlineData(900, 1400, 800, 300)]
    [InlineData(34, 900, 800, Inspector.MinNotesHeight)]
    [InlineData(300, 1751.2, 1751.2, 300)]
    [InlineData(299.2, 1750.4, 1751.2, 300)]
    public void NotesFillThePanelDownToItsBottom(double notes, double content, double shown, double expected) =>
        Assert.Equal(expected, Inspector.NotesHeight(notes, content, shown));

    [Theory]
    [InlineData(1.25)]
    [InlineData(1.5)]
    [InlineData(1.75)]
    public void NotesHeightConvergesAtFractionalDpiScales(double scale)
    {
        // Simulate pixel-snapped WinUI layout measurements at fractional DPI scales.
        double Snap(double dips) => Math.Round(dips * scale) / scale;
        var shown = Snap(813.4);
        var otherContent = Snap(512.7);
        var minHeight = Inspector.MinNotesHeight;
        var converged = false;

        for (var pass = 0; pass < 10; pass++)
        {
            var notesActual = Snap(minHeight);
            var contentActual = Snap(otherContent + notesActual);
            var next = Inspector.NotesHeight(notesActual, contentActual, shown);
            if (Math.Abs(next - minHeight) < 1)
            {
                converged = true;
                break;
            }
            minHeight = next;
        }
        Assert.True(converged, $"FitNotes oscillated at scale {scale}");
    }
}
