using OpenBoard.Core;
using Xunit;

namespace OpenBoard.Core.Tests;

public class AttachmentTests
{
    private static (Project Project, TaskItem Task) CreateTask(ProjectStore store, string title = "Attach files")
    {
        var project = store.CreateProject("Files");
        var todo = store.Lanes(project.Id).First(lane => lane.Status == TaskStatus.Todo);
        var task = store.CreateTask(todo.Id, title, false);
        return (project, task);
    }

    [Fact]
    public void AttachmentsRoundTripAddListPathHistoryMissingAndRemove()
    {
        using var temp = new TempStore();
        var (_, task) = CreateTask(temp.Store);

        var photoSrc = Path.Combine(temp.Folder, "photo.PNG");
        var photoBytes = new byte[] { 137, 80, 78, 71, 1, 2, 3 };
        File.WriteAllBytes(photoSrc, photoBytes);

        var notesSrc = Path.Combine(temp.Folder, "notes.txt");
        File.WriteAllText(notesSrc, "hello attachment");

        var image = temp.Store.AddAttachment(task.Id, photoSrc);
        var doc = temp.Store.AddAttachment(task.Id, notesSrc, "Summary.txt");

        Assert.Equal(task.Id, image.TaskId);
        Assert.Equal("photo.PNG", image.Filename);
        Assert.Equal("image/png", image.MimeType);
        Assert.Equal(photoBytes.Length, image.SizeBytes);
        Assert.Matches(@"^[0-9a-f]{32}\.png$", image.StorageKey);

        Assert.Equal("Summary.txt", doc.Filename);
        Assert.Equal("text/plain", doc.MimeType);
        Assert.Matches(@"^[0-9a-f]{32}\.txt$", doc.StorageKey);

        var list = temp.Store.Attachments(task.Id);
        Assert.Equal(2, list.Count);
        Assert.Equal(new[] { image.Id, doc.Id }, list.Select(item => item.Id).ToArray());

        var imagePath = temp.Store.AttachmentPath(image.Id);
        var docPath = temp.Store.AttachmentPath(doc.Id);
        Assert.Equal(
            Path.TrimEndingDirectorySeparator(Path.GetFullPath(NoteImages.AttachmentsDir(temp.Path))),
            Path.TrimEndingDirectorySeparator(Path.GetDirectoryName(imagePath)!));
        Assert.Equal(photoBytes, File.ReadAllBytes(imagePath));
        Assert.Equal("hello attachment", File.ReadAllText(docPath));
        Assert.True(NoteImages.IsSafeExistingFile(imagePath));

        Assert.Contains(temp.Store.TaskHistory(task.Id), change => change.Field == "attachments" && change.NewValue == "photo.PNG");

        // Deleting the file on disk leaves AttachmentPath pointing to the expected location so UI can show Missing file.
        File.Delete(docPath);
        Assert.Equal(docPath, temp.Store.AttachmentPath(doc.Id));
        Assert.False(NoteImages.IsSafeExistingFile(docPath));

        temp.Store.RemoveAttachment(doc.Id);
        temp.Store.RemoveAttachment(image.Id);
        Assert.False(File.Exists(imagePath));
        Assert.Empty(temp.Store.Attachments(task.Id));
    }

    [Fact]
    public async Task BackupsKeepAttachedFilesAndAnImportBringsThemBack()
    {
        using var temp = new TempStore();
        var (_, task) = CreateTask(temp.Store);
        var source = Path.Combine(temp.Folder, "spec.txt");
        File.WriteAllText(source, "spec");
        var file = temp.Store.AddAttachment(task.Id, source);
        var copy = Path.Combine(Backups.Folder(temp.Path), "attachments", file.StorageKey);
        var settings = AppSettings.InMemory();
        var model = temp.Model(settings);

        settings.Set(SettingKey.BackUpAttachments, false);
        Assert.True(Backups.BackUp(model));
        Assert.False(File.Exists(copy));
        settings.Set(SettingKey.BackUpAttachments, true);
        string? error = null;
        Assert.True(await Backups.BackUpAsync(temp.Path, settings, message => error = message));
        Assert.Null(error);
        Assert.Equal("spec", File.ReadAllText(copy));

        temp.Store.DeleteTask(task.Id);
        var backup = Directory.GetFiles(Backups.Folder(temp.Path), "*.json").Last();
        Assert.NotNull(model.ImportJson(File.ReadAllText(backup), ImportMode.Merge));
        Assert.Equal(new AttachmentCopies { Copied = 1 }, model.RestoreAttachments(backup));
        Assert.Equal("spec", File.ReadAllText(temp.Store.AttachmentPath(file.Id)));
    }

    [Fact]
    public void AttachmentsRejectInvalidInputsAndInMemoryStore()
    {
        using var memory = ProjectStore.Open(ProjectStore.InMemory);
        var (_, memTask) = CreateTask(memory);
        using var temp = new TempStore();
        var (_, task) = CreateTask(temp.Store);
        var source = Path.Combine(temp.Folder, "sample.txt");
        File.WriteAllText(source, "abc");

        var memError = Assert.Throws<CoreException>(() => memory.AddAttachment(memTask.Id, source));
        Assert.Equal(CoreErrorKind.InvalidInput, memError.Kind);

        var dirError = Assert.Throws<CoreException>(() => temp.Store.AddAttachment(task.Id, temp.Folder));
        Assert.Equal(CoreErrorKind.InvalidInput, dirError.Kind);

        var missingError = Assert.Throws<CoreException>(() => temp.Store.AttachmentPath("missing-id"));
        Assert.Equal(CoreErrorKind.NotFound, missingError.Kind);

        Assert.Throws<CoreException>(() => temp.Store.AddAttachment(task.Id, Path.Combine(temp.Folder, "nope.txt")));
    }

    [Fact]
    public void NoteImagesOnlyPreviewValidCoreBackedLocalImages()
    {
        using var temp = new TempStore();
        var (_, task) = CreateTask(temp.Store);

        var imageSrc = Path.Combine(temp.Folder, "diagram.PNG");
        var imageBytes = new byte[] { 1, 2, 3, 4 };
        File.WriteAllBytes(imageSrc, imageBytes);
        var docSrc = Path.Combine(temp.Folder, "readme.txt");
        File.WriteAllText(docSrc, "not an image");

        var image = temp.Store.AddAttachment(task.Id, imageSrc, "diagram.PNG");
        var doc = temp.Store.AddAttachment(task.Id, docSrc);

        var siblingDir = Path.Combine(temp.Folder, "attachments2");
        Directory.CreateDirectory(siblingDir);
        File.WriteAllBytes(Path.Combine(siblingDir, "evil.png"), [9, 9]);

        var subDir = Path.Combine(NoteImages.AttachmentsDir(temp.Path), "sub");
        Directory.CreateDirectory(subDir);
        File.WriteAllBytes(Path.Combine(subDir, "nested.png"), [8, 8]);

        var snippet = NoteImages.MarkdownSnippet(image.Filename, image.StorageKey);
        Assert.Equal($"![diagram](attachments/{image.StorageKey})", snippet);

        var markdown = string.Join(" ",
            snippet,
            "![Missing](attachments/00000000000000000000000000000000.png)",
            "![Traversal](attachments/../diagram.PNG)",
            "![Sibling](attachments2/evil.png)",
            "![Nested](attachments/sub/nested.png)",
            "![Remote](https://example.com/test.png)",
            "![Http](http://example.com/test.png)",
            "![Data](data:image/png;base64,AAAA)",
            "![File](file:///tmp/diagram.png)",
            $"![Text](attachments/{doc.StorageKey})",
            "![Bad](attachments/bad\0.png)",
            "![Stream](attachments/diagram.png:stream)");

        var found = Assert.Single(NoteImages.ExtractLocalImages(temp.Path, markdown));
        Assert.Equal("diagram", found.Alt);
        Assert.Equal(imageBytes, File.ReadAllBytes(found.FullPath));
        Assert.Equal(temp.Store.AttachmentPath(image.Id), found.FullPath);
        Assert.Empty(NoteImages.ExtractLocalImages(ProjectStore.InMemory, snippet));
    }

    [Fact]
    public void NoteImagesSkipSymlinkTargets()
    {
        using var temp = new TempStore();
        var attachmentsDir = NoteImages.AttachmentsDir(temp.Path);
        Directory.CreateDirectory(attachmentsDir);
        var outside = Path.Combine(temp.Folder, "secret.png");
        File.WriteAllBytes(outside, [1, 2, 3]);
        var linkKey = $"{Guid.NewGuid():N}.png";
        var linkPath = Path.Combine(attachmentsDir, linkKey);

        File.CreateSymbolicLink(linkPath, outside);

        Assert.False(NoteImages.IsSafeExistingFile(linkPath));
        Assert.Empty(NoteImages.ExtractLocalImages(temp.Path, $"![Leak](attachments/{linkKey})"));
    }

    [Fact]
    public void HelpersFormatSizesSanitizeAltTextAndDetectImages()
    {
        Assert.Equal("0 B", NoteImages.FormatFileSize(-5));
        Assert.Equal("0 B", NoteImages.FormatFileSize(0));
        Assert.Equal("512 B", NoteImages.FormatFileSize(512));
        Assert.Equal("1.5 KB", NoteImages.FormatFileSize(1536));
        Assert.Equal("2 MB", NoteImages.FormatFileSize(2 * 1024 * 1024));
        Assert.Equal("1.5 GB", NoteImages.FormatFileSize((long)(1.5 * 1024 * 1024 * 1024)));

        Assert.Equal("![shot (final)](attachments/abc.png)", NoteImages.MarkdownSnippet("shot [final].png", "abc.png"));
        Assert.Equal(@"C:\Users\demo\attachments\a.png", NoteImages.NormalizeDisplayPath(@"\\?\C:\Users\demo\attachments\a.png"));
        Assert.Equal(@"\\server\share\a.png", NoteImages.NormalizeDisplayPath(@"\\?\UNC\server\share\a.png"));
        Assert.True(NoteImages.IsPreviewableImage("photo.JPG", "0123456789abcdef0123456789abcdef"));
        Assert.True(NoteImages.IsPreviewableImage("image", "0123456789abcdef0123456789abcdef.webp"));
        Assert.False(NoteImages.IsPreviewableImage("report.pdf", "0123456789abcdef0123456789abcdef.pdf"));
    }

    [Fact]
    public void AppModelAttachmentHelpersRoundTripAndFireReloaded()
    {
        using var temp = new TempStore();
        var model = temp.Model();
        var (_, task) = CreateTask(temp.Store);
        model.Reload();

        var reloadedCount = 0;
        model.Reloaded += () => reloadedCount++;

        var good = Path.Combine(temp.Folder, "spec.txt");
        File.WriteAllText(good, "spec");
        var added = model.AddAttachment(task.Id, good);
        Assert.NotNull(added);
        Assert.Equal(1, reloadedCount);
        Assert.Single(model.AttachmentsFor(task.Id));
        Assert.True(File.Exists(model.AttachmentPath(added.Id)));

        var second = Path.Combine(temp.Folder, "extra.txt");
        File.WriteAllText(second, "extra");
        var batchCount = model.AddAttachments(task.Id, new (string, string?)[] { (second, "renamed.txt"), (temp.Folder, "folder") });
        Assert.Equal(1, batchCount);
        Assert.Equal(2, reloadedCount);
        Assert.Equal(2, model.AttachmentsFor(task.Id).Count);
        Assert.Contains("folder", model.ErrorMessage ?? "");

        Assert.True(model.RemoveAttachment(added.Id));
        Assert.Equal(3, reloadedCount);
        Assert.Single(model.AttachmentsFor(task.Id));
    }
}

