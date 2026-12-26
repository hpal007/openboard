using Windows.Storage;

namespace OpenBoard.App;

static class PickerPath
{
    public static async Task<(string Path, bool Temporary)?> LocalAsync(StorageFile file)
    {
        if (!string.IsNullOrEmpty(file.Path) && File.Exists(file.Path))
            return (file.Path, false);

        var ext = Path.GetExtension(file.Name);
        var temp = Path.Combine(Path.GetTempPath(), $"openboard-pick-{Guid.NewGuid():N}{ext}");
        await using (var input = await file.OpenStreamForReadAsync())
        await using (var output = File.Create(temp))
            await input.CopyToAsync(output);
        return File.Exists(temp) ? (temp, true) : null;
    }

    public static void DeleteTemporary(string path, bool temporary)
    {
        if (!temporary) return;
        try { File.Delete(path); }
        catch { }
    }
}
