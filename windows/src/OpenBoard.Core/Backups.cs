using System.Globalization;

namespace OpenBoard.Core;

public static class Backups
{
    public const int Kept = 14;
    private static int backgroundRunning;

    public static string Folder(string storePath) =>
        Path.Combine(Path.GetDirectoryName(Path.GetFullPath(storePath)) ?? ".", "Backups");

    public static DateTime? LastBackup(AppSettings settings)
    {
        var seconds = settings.Double(SettingKey.LastBackupAt);
        return seconds > 0 ? DateTimeOffset.FromUnixTimeMilliseconds((long)(seconds * 1000)).LocalDateTime : null;
    }

    public static bool IsDue(AppSettings settings)
    {
        if (!settings.Bool(SettingKey.AutomaticBackups)) return false;
        return LastBackup(settings) is not { } last || Day.Now() - last >= TimeSpan.FromDays(1);
    }

    public static bool RunIfDue(AppModel model) => IsDue(model.Settings) && BackUp(model);

    public static Task<bool> RunIfDueAsync(string storePath, AppSettings settings, Action<string>? onError = null)
    {
        if (!IsDue(settings) || Interlocked.CompareExchange(ref backgroundRunning, 1, 0) != 0)
            return Task.FromResult(false);
        return Task.Run(() =>
        {
            try
            {
                if (!IsDue(settings)) return false;
                using var store = ProjectStore.Open(storePath);
                var json = store.ExportJson();
                return WriteBackup(storePath, settings, json, onError);
            }
            catch (CoreException error)
            {
                onError?.Invoke($"Backup failed: {error.UserMessage}");
                return false;
            }
            finally
            {
                Interlocked.Exchange(ref backgroundRunning, 0);
            }
        });
    }

    public static bool BackUp(AppModel model)
    {
        if (model.ExportJson() is not { } json) return false;
        return WriteBackup(model.StorePath, model.Settings, json, message => model.ErrorMessage = message);
    }

    private static bool WriteBackup(string storePath, AppSettings settings, string json, Action<string>? onError)
    {
        var folder = Folder(storePath);
        var now = Day.Now();
        var stamp = now.ToString("yyyy-MM-ddTHH-mm-ss", CultureInfo.InvariantCulture);
        try
        {
            Directory.CreateDirectory(folder);
            var path = Path.Combine(folder, $"OpenBoard {stamp}.json");
            var temporary = path + ".tmp";
            File.WriteAllText(temporary, json);
            File.Move(temporary, path, overwrite: true);
            settings.Set(SettingKey.LastBackupAt, new DateTimeOffset(now).ToUnixTimeMilliseconds() / 1000.0);
            Prune(folder);
            return true;
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            onError?.Invoke($"Backup failed: {error.Message}");
            return false;
        }
    }

    private static void Prune(string folder)
    {
        var backups = Directory.GetFiles(folder, "*.json").OrderByDescending(Path.GetFileName, StringComparer.Ordinal).ToList();
        foreach (var old in backups.Skip(Kept))
        {
            try { File.Delete(old); }
            catch (IOException) { }
        }
    }
}
