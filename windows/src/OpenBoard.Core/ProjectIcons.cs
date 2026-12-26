using System.Globalization;
using System.Text;

namespace OpenBoard.Core;

public static class ProjectIcons
{
    public static IEnumerable<string> Search(string query)
    {
        var words = query.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (var name in All)
            if (words.All(word => name.Contains(word, StringComparison.OrdinalIgnoreCase))
                && seen.Add(VectorPath(name) ?? Glyph(name))) yield return name;
    }

    // Vector paths adapted from Lucide / Feather icons (ISC / MIT).
    // See windows/LICENSES/Lucide-LICENSE.txt.
    private static readonly Dictionary<string, string> VectorPaths = new(StringComparer.OrdinalIgnoreCase)
    {
        ["apple.terminal"] = "M4 17l6-6-6-6 M12 19h8",
        ["chevron.left.forwardslash.chevron.right"] = "M16 18l6-6-6-6 M8 6l-6 6 6 6",
        ["square.stack.3d.up"] = "M12 2L2 7l10 5 10-5-10-5z M2 17l10 5 10-5 M2 12l10 5 10-5",
        ["globe.americas"] = "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20z M2 12h20 M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z",
        ["globe"] = "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20z M2 12h20 M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z",
        ["bolt"] = "M13 2L3 14h9l-1 8 10-12h-9l1-8z",
        ["sparkles"] = "M12 3l1.9 5.1L19 10l-5.1 1.9L12 17l-1.9-5.1L5 10l5.1-1.9L12 3z M19 15l.9 2.1L22 18l-2.1.9L19 21l-.9-2.1L16 18l2.1-.9L19 15z",
        ["cylinder.split.1x2"] = "M12 3c-4.97 0-9 1.34-9 3s4.03 3 9 3 9-1.34 9-3-4.03-3-9-3z M3 6v12c0 1.66 4.03 3 9 3s9-1.34 9-3V6 M3 12c0 1.66 4.03 3 9 3s9-1.34 9-3",
        ["shield"] = "M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z",
        ["paintpalette"] = "M12 2a10 10 0 0 0 0 20 2 2 0 0 0 2-2v-.5a2 2 0 0 1 2-2h1.5A4.5 4.5 0 0 0 22 13c0-6.08-4.48-11-10-11z M7.5 11.5a1 1 0 1 0 0-2 1 1 0 0 0 0 2z M11.5 7.5a1 1 0 1 0 0-2 1 1 0 0 0 0 2z M16.5 10.5a1 1 0 1 0 0-2 1 1 0 0 0 0 2z",
        ["cpu"] = "M6 6h12v12H6z M9 9h6v6H9z M9 2v4 M15 2v4 M9 18v4 M15 18v4 M2 9h4 M2 15h4 M18 9h4 M18 15h4",
        ["flame"] = "M12 22c4.42 0 8-3.58 8-8 0-4-3-7-5-10-1 2.5-3 3.5-3 3.5S13 4 10 2c0 4-3 6-4 9-1 2.5-1 5 0 7 1.15 2.4 3.4 4 6 4z",
        ["target"] = "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20z M12 6a6 6 0 1 0 0 12 6 6 0 1 0 0-12z M12 10a2 2 0 1 0 0 4 2 2 0 1 0 0-4z",
        ["briefcase"] = "M4 7h16a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V9a2 2 0 0 1 2-2z M8 7V5a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2",
        ["book"] = "M4 19.5A2.5 2.5 0 0 1 6.5 17H20 M4 4.5A2.5 2.5 0 0 1 6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15z",
        ["wrench.and.screwdriver"] = "M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.77-3.77a6 6 0 0 1-7.94 7.94l-6.91 6.91a2.12 2.12 0 0 1-3-3l6.91-6.91a6 6 0 0 1 7.94-7.94l-3.76 3.76z",
        ["heart"] = "M20.84 4.61a5.5 5.5 0 0 0-7.78 0L12 5.67l-1.06-1.06a5.5 5.5 0 0 0-7.78 7.78l1.06 1.06L12 21.23l7.78-7.78 1.06-1.06a5.5 5.5 0 0 0 0-7.78z",
        ["star"] = "M12 2l3.09 6.26L22 9.27l-5 4.87 1.18 6.88L12 17.77l-6.18 3.25L7 14.14 2 9.27l6.91-1.01L12 2z",
        ["house"] = "M3 9l9-7 9 7v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z M9 22V12h6v10",
    };

    public static string? VectorPath(string? icon)
    {
        if (string.IsNullOrWhiteSpace(icon)) return null;
        var name = icon.Trim();
        foreach (var suffix in new[] { ".fill", ".inverse", ".circle" })
        {
            if (VectorPaths.TryGetValue(name, out var path)) return path;
            if (name.EndsWith(suffix, StringComparison.Ordinal)) name = name[..^suffix.Length];
        }
        return VectorPaths.TryGetValue(name, out var found) ? found : null;
    }

    public static readonly string[] All =
    {
        "star.fill", "bookmark.fill", "heart.fill", "flag.fill", "bolt.fill", "triangle.fill", "asterisk", "bell.fill",
        "lightbulb.fill", "square.on.circle.fill", "square.grid.2x2.fill", "circle.grid.3x3.fill",
        "square.stack.3d.up.fill", "cylinder.split.1x2.fill", "tray.fill", "square.on.square.fill",
        "folder.fill", "tray.full.fill", "calendar", "envelope.fill", "checkmark.square.fill", "doc.fill", "book.fill",
        "ellipsis.bubble.fill", "person.2.fill", "apple.terminal.fill", "wrench.and.screwdriver.fill", "square.fill",
        "oval.fill", "circle.fill", "moon.fill", "sun.max.fill", "globe.americas.fill", "leaf.fill", "cloud.fill",
        "pawprint.fill", "basket.fill", "gift.fill", "bed.double.fill", "fork.knife", "dumbbell.fill", "airplane",
        "music.note", "paintpalette.fill", "video.fill", "bandage.fill", "chevron.left.forwardslash.chevron.right",
        "baseball.fill", "house.fill", "briefcase.fill", "cart.fill", "camera.fill", "gamecontroller.fill",
        "graduationcap.fill", "sparkles", "chart.bar.fill", "paintbrush.fill", "building.2.fill", "car.fill",
        "figure.run", "brain.head.profile", "flame.fill", "tag.fill", "key.fill", "lock.fill", "mappin",
        "cup.and.saucer.fill", "scissors", "wand.and.stars", "puzzlepiece.fill", "trophy.fill", "target", "hammer.fill",
        "globe", "laptopcomputer", "iphone", "headphones", "film.fill", "photo.fill", "newspaper.fill",
        "cross.case.fill", "stethoscope", "pills.fill", "dollarsign.circle.fill", "creditcard.fill", "banknote.fill",
        "chart.pie.fill", "link", "server.rack", "cpu.fill", "antenna.radiowaves.left.and.right", "network",
        "shield.fill", "eye.fill", "hand.raised.fill", "atom", "flask.fill", "tree.fill", "mountain.2.fill", "snowflake",
        "drop.fill", "bicycle", "sailboat.fill", "tram.fill", "shippingbox.fill", "list.bullet.clipboard.fill",
        "pencil", "note.text", "bubble.left.and.bubble.right.fill", "phone.fill", "face.smiling.inverse",
    };

    public const string DefaultIcon = "folder";
    public const string FolderGlyph = "";

    private static readonly Dictionary<string, string> Glyphs = new()
    {
        ["star"] = "", ["bookmark"] = "", ["heart"] = "", ["flag"] = "", ["bolt"] = "",
        ["triangle"] = "", ["asterisk"] = "", ["bell"] = "", ["lightbulb"] = "",
        ["square.on.circle"] = "", ["square.grid.2x2"] = "", ["circle.grid.3x3"] = "",
        ["square.stack.3d.up"] = "", ["cylinder.split.1x2"] = "", ["tray"] = "",
        ["square.on.square"] = "", ["folder"] = FolderGlyph, ["tray.full"] = "", ["calendar"] = "",
        ["envelope"] = "", ["checkmark.square"] = "", ["doc"] = "", ["book"] = "",
        ["ellipsis.bubble"] = "", ["person.2"] = "", ["apple.terminal"] = "",
        ["wrench.and.screwdriver"] = "", ["square"] = "", ["oval"] = "", ["circle"] = "",
        ["moon"] = "", ["sun.max"] = "", ["globe.americas"] = "", ["leaf"] = "",
        ["cloud"] = "", ["pawprint"] = "", ["basket"] = "", ["gift"] = "", ["bed.double"] = "",
        ["fork.knife"] = "", ["dumbbell"] = "", ["airplane"] = "", ["music.note"] = "",
        ["paintpalette"] = "", ["video"] = "", ["bandage"] = "",
        ["chevron.left.forwardslash.chevron.right"] = "", ["baseball"] = "", ["house"] = "",
        ["briefcase"] = "", ["cart"] = "", ["camera"] = "", ["gamecontroller"] = "",
        ["graduationcap"] = "", ["sparkles"] = "", ["chart.bar"] = "", ["paintbrush"] = "",
        ["building.2"] = "", ["car"] = "", ["figure.run"] = "", ["brain.head.profile"] = "",
        ["flame"] = "", ["tag"] = "", ["key"] = "", ["lock"] = "", ["mappin"] = "",
        ["cup.and.saucer"] = "", ["scissors"] = "", ["wand.and.stars"] = "", ["puzzlepiece"] = "",
        ["trophy"] = "", ["target"] = "", ["hammer"] = "", ["globe"] = "",
        ["laptopcomputer"] = "", ["iphone"] = "", ["headphones"] = "", ["film"] = "",
        ["photo"] = "", ["newspaper"] = "", ["cross.case"] = "", ["stethoscope"] = "",
        ["pills"] = "", ["dollarsign.circle"] = "", ["creditcard"] = "", ["banknote"] = "",
        ["chart.pie"] = "", ["link"] = "", ["server.rack"] = "", ["cpu"] = "",
        ["antenna.radiowaves.left.and.right"] = "", ["network"] = "", ["shield"] = "",
        ["eye"] = "", ["hand.raised"] = "", ["atom"] = "", ["flask"] = "", ["tree"] = "",
        ["mountain.2"] = "", ["snowflake"] = "", ["drop"] = "", ["bicycle"] = "",
        ["sailboat"] = "", ["tram"] = "", ["shippingbox"] = "", ["list.bullet.clipboard"] = "",
        ["pencil"] = "", ["note.text"] = "", ["bubble.left.and.bubble.right"] = "", ["phone"] = "",
        ["face.smiling.inverse"] = "", ["face.smiling"] = "",
    };

    public static string Glyph(string icon)
    {
        if (string.IsNullOrEmpty(icon)) return FolderGlyph;
        var name = icon;
        foreach (var suffix in new[] { ".fill", ".inverse", ".circle" })
        {
            if (Glyphs.TryGetValue(name, out var glyph)) return glyph;
            if (name.EndsWith(suffix, StringComparison.Ordinal)) name = name[..^suffix.Length];
        }
        return Glyphs.TryGetValue(name, out var found) ? found : FolderGlyph;
    }

    public static bool IsEmoji(string icon)
    {
        if (string.IsNullOrEmpty(icon)) return false;
        var rune = icon.EnumerateRunes().First();
        return rune.Value > 0x7F && (EmojiCatalog.IsEmoji(rune) || Rune.GetUnicodeCategory(rune) == UnicodeCategory.OtherSymbol);
    }
}
