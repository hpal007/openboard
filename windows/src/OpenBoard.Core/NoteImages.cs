using System.Globalization;
using System.Text.RegularExpressions;

namespace OpenBoard.Core;

public static partial class NoteImages
{
    public static readonly string[] SupportedExtensions = [".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp"];

    private static readonly char[] UnsafePathChars = ['"', '\0', '\r', '\n'];

    public static string AttachmentsDir(string storePath)
    {
        var folder = Path.GetDirectoryName(storePath);
        return Path.Combine(string.IsNullOrEmpty(folder) ? "." : folder, "attachments");
    }

    public static string NormalizeDisplayPath(string path)
    {
        if (path.StartsWith(@"\\?\UNC\", StringComparison.OrdinalIgnoreCase))
        {
            return @"\\" + path[@"\\?\UNC\".Length..];
        }
        if (path.StartsWith(@"\\?\", StringComparison.Ordinal) && path.Length >= 6 && char.IsAsciiLetter(path[4]) && path[5] == ':')
        {
            return path[@"\\?\".Length..];
        }
        return path;
    }

    public static bool IsSupportedImage(string fileNameOrPath)
    {
        var ext = Path.GetExtension(fileNameOrPath);
        return !string.IsNullOrEmpty(ext) && SupportedExtensions.Contains(ext, StringComparer.OrdinalIgnoreCase);
    }

    public static bool IsPreviewableImage(string filename, string storageKey) =>
        IsSupportedImage(filename) || IsSupportedImage(storageKey);

    public static string MarkdownSnippet(string fileName, string storageKey)
    {
        var alt = Path.GetFileNameWithoutExtension(fileName)
            .Replace('[', '(')
            .Replace(']', ')')
            .Replace('\r', ' ')
            .Replace('\n', ' ')
            .Trim();
        return $"![{alt}](attachments/{storageKey})";
    }

    public static string FormatFileSize(long bytes)
    {
        if (bytes < 0) bytes = 0;
        if (bytes < 1024) return $"{bytes} B";
        var kb = bytes / 1024.0;
        if (kb < 1024) return $"{kb.ToString("0.#", CultureInfo.InvariantCulture)} KB";
        var mb = kb / 1024.0;
        if (mb < 1024) return $"{mb.ToString("0.#", CultureInfo.InvariantCulture)} MB";
        var gb = mb / 1024.0;
        return $"{gb.ToString("0.#", CultureInfo.InvariantCulture)} GB";
    }

    public static bool IsSafeExistingFile(string? fullPath)
    {
        if (string.IsNullOrWhiteSpace(fullPath) || !Path.IsPathFullyQualified(fullPath)) return false;
        if (fullPath.IndexOfAny(UnsafePathChars) >= 0) return false;
        try
        {
            var info = new FileInfo(fullPath);
            return info.Exists
                && info.LinkTarget is null
                && !info.Attributes.HasFlag(FileAttributes.ReparsePoint)
                && !info.Attributes.HasFlag(FileAttributes.Directory);
        }
        catch (Exception ex) when (ex is ArgumentException or IOException or UnauthorizedAccessException or NotSupportedException)
        {
            return false;
        }
    }

    /// <summary>
    /// Extracts only local attachment image paths under the store's attachments directory.
    /// Remote URLs, traversal segments, symlinks/reparse points, and missing files are skipped.
    /// </summary>
    public static List<(string Alt, string FullPath)> ExtractLocalImages(string storePath, string markdown)
    {
        var result = new List<(string, string)>();
        if (string.IsNullOrWhiteSpace(storePath) || storePath == ProjectStore.InMemory || string.IsNullOrWhiteSpace(markdown))
        {
            return result;
        }
        var root = Path.TrimEndingDirectorySeparator(Path.GetFullPath(AttachmentsDir(storePath)));
        if (!Directory.Exists(root)) return result;
        var rootInfo = new DirectoryInfo(root);
        if (rootInfo.LinkTarget is not null || rootInfo.Attributes.HasFlag(FileAttributes.ReparsePoint)) return result;

        var comparison = OperatingSystem.IsWindows() ? StringComparison.OrdinalIgnoreCase : StringComparison.Ordinal;
        foreach (Match match in ImagePattern().Matches(markdown))
        {
            var alt = match.Groups[1].Value.Trim();
            var raw = match.Groups[2].Value.Trim();
            if (raw.Contains("://", StringComparison.Ordinal)
                || raw.StartsWith("data:", StringComparison.OrdinalIgnoreCase)
                || raw.StartsWith("file:", StringComparison.OrdinalIgnoreCase)
                || raw.StartsWith('/')
                || raw.StartsWith('\\')
                || raw.Contains("..", StringComparison.Ordinal)
                || raw.IndexOfAny(UnsafePathChars) >= 0)
            {
                continue;
            }
            var normalized = raw.Replace('\\', '/');
            if (!normalized.StartsWith("attachments/", StringComparison.OrdinalIgnoreCase)) continue;
            var fileName = normalized["attachments/".Length..];
            if (string.IsNullOrWhiteSpace(fileName)
                || fileName.Contains('/')
                || fileName.Contains(':')
                || fileName.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0
                || fileName.Any(char.IsControl)
                || !IsSupportedImage(fileName))
            {
                continue;
            }
            var fullPath = Path.GetFullPath(Path.Combine(root, fileName));
            var parent = Path.GetDirectoryName(fullPath);
            if (parent is null || !string.Equals(Path.TrimEndingDirectorySeparator(parent), root, comparison)) continue;
            if (IsSafeExistingFile(fullPath)) result.Add((alt, fullPath));
        }
        return result;
    }

    [GeneratedRegex(@"!\[([^\]]*)\]\(([^)\s]+)\)", RegexOptions.Compiled)]
    private static partial Regex ImagePattern();
}
