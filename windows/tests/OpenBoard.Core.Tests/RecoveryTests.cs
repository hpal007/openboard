using OpenBoard.Core;
using Xunit;

namespace OpenBoard.Core.Tests;

public class RecoveryTests
{
    [Fact]
    public void AFileThatIsNoDatabasePointsToTheBackupsAndOpensOnceRepaired()
    {
        using var temp = new TempStore(seeded: true);
        var folder = Directory.CreateTempSubdirectory("openboard-recovery-");
        try
        {
            var path = Path.Combine(folder.FullName, "OpenBoard.sqlite");
            File.WriteAllText(path, string.Concat(Enumerable.Repeat("not a database ", 400)));
            var error = Assert.Throws<CoreException>(() => ProjectStore.Open(path));
            Assert.Contains("recent backup", Recovery.Hint(error.Message));

            // The failed try leaves nothing behind that keeps a repaired file from opening.
            File.Delete(path);
            using var repaired = ProjectStore.Open(path);
            Assert.Empty(repaired.Projects(true));
        }
        finally
        {
            folder.Delete(true);
        }
    }

    [Theory]
    [InlineData("database disk image is malformed", "recent backup")]
    [InlineData("database is locked", "Another program")]
    [InlineData("The process cannot access the file because it is being used by another process.", "Another program")]
    [InlineData("unable to open database file", "permission")]
    public void TheHintFitsTheProblem(string error, string hint) => Assert.Contains(hint, Recovery.Hint(error));
}
