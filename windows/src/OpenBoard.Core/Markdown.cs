using System.Text.RegularExpressions;

namespace OpenBoard.Core;


public enum MdColor { Secondary, Tertiary, Accent, Link, Purple, Pink, Teal, Blue, Orange, Red }

[Flags]
public enum MdStyle
{
    None = 0,
    Hidden = 1,
    Bold = 2,
    Italic = 4,
    Strike = 8,
    Code = 16,
    Mono = 32,
    Small = 64,
}

public sealed record MdSpan(int Start, int Length, MdStyle Style, MdColor? Color = null, string? Link = null);

public enum MdSymbol { None, Bullet, Unchecked, Checked }

public sealed record MdLine(int Start, int Length, bool IsActive)
{
    public int HeadingLevel { get; init; }
    public MdSymbol Symbol { get; init; }
    public int SymbolLength { get; init; }
    public int HangLength { get; init; }
    public int CheckIndex { get; init; } = -1;
    public bool IsNumbered { get; init; }
    public bool IsQuote { get; init; }
    public bool IsRule { get; init; }
    public int CodeBlock { get; init; }
    public bool IsFence { get; init; }
    public string Language { get; init; } = "";
    public string? ImageSource { get; init; }
    public string ImageAlt { get; init; } = "";
}

public sealed record MdResult(IReadOnlyList<MdLine> Lines, IReadOnlyList<MdSpan> Spans)
{
    public IReadOnlyDictionary<int, string> CodeBlocks { get; init; } = new Dictionary<int, string>();
}

public static class MarkdownStyler
{
    public const double CodePadding = 12;
    public static readonly double[] HeadingSizes = { 22, 18, 16, 15, 14, 14 };

    private static Regex R(string pattern) => new(pattern, RegexOptions.CultureInvariant);

    private static readonly Regex Heading = R(@"^(#{1,6})\s+");
    private static readonly Regex Check = R(@"^(\s*)([-*+])\s+\[([ xX])\]\s+");
    private static readonly Regex Bullet = R(@"^(\s*)([-*+])\s+");
    private static readonly Regex Numbered = R(@"^(\s*)\d+[.)]\s+");
    private static readonly Regex Quote = R(@"^>\s?");
    private static readonly Regex Rule = R(@"^\s*(-{3,}|\*{3,}|_{3,})\s*$");
    private static readonly Regex InlineCode = R(@"`([^`\n]+)`");
    private static readonly Regex Fence = R(@"^\s*(```)");
    private static readonly Regex OneLineFence = R(@"^\s*(```)(.+?)(```)\s*$");
    private static readonly Regex BoldPattern = R(@"(\*\*|__)(?=\S)(.+?)(?<=\S)\1");
    private static readonly Regex ItalicPattern = R(@"(?<![*_\w])([*_])(?=[^\s*_])(.+?)(?<=[^\s*_])\1(?![*_\w])");
    private static readonly Regex StrikePattern = R(@"~~(?=\S)(.+?)(?<=\S)~~");
    private static readonly Regex LinkPattern = R(@"\[([^\]\n]+)\]\(([^)\s]+)\)");
    private static readonly Regex ImagePattern = R(@"!\[([^\]\n]*)\]\(([^)\s]+)\)");
    private static readonly Regex BareUrl = R(@"https?://[^\s<>\]]+");

    public static List<(int Start, int Length)> Paragraphs(string text)
    {
        var lines = new List<(int, int)>();
        var start = 0;
        for (var index = 0; index < text.Length; index++)
        {
            var c = text[index];
            if (c != '\r' && c != '\n') continue;
            lines.Add((start, index - start));
            if (c == '\r' && index + 1 < text.Length && text[index + 1] == '\n') index++;
            start = index + 1;
        }
        lines.Add((start, text.Length - start));
        return lines;
    }

    public static MdResult Style(string text, int? activeStart, int activeLength = 0)
    {
        var lines = new List<MdLine>();
        var spans = new List<MdSpan>();
        var blocks = new Dictionary<int, List<string>>();
        var inFence = false;
        var language = "";
        var block = 0;
        foreach (var (start, length) in Paragraphs(text))
        {
            var isActive = activeStart is { } a && (activeLength == 0
                ? a >= start && a <= start + length
                : a < start + length + 1 && a + activeLength > start);
            var raw = text.Substring(start, length);
            var line = new MdLine(start, length, isActive);

            if (!inFence && OneLineFence.Match(raw) is { Success: true } one)
            {
                spans.Add(new MdSpan(start + one.Groups[2].Index, one.Groups[2].Length, MdStyle.Code));
                foreach (var marker in new[] { one.Groups[1], one.Groups[3] })
                {
                    spans.Add(new MdSpan(start + marker.Index, marker.Length, MdStyle.Mono | (isActive ? 0 : MdStyle.Hidden), MdColor.Secondary));
                }
                lines.Add(line);
                continue;
            }
            if (Fence.Match(raw) is { Success: true } fence)
            {
                var label = raw[(fence.Groups[1].Index + fence.Groups[1].Length)..].Trim();
                if (!inFence)
                {
                    block++;
                    language = label.ToLowerInvariant();
                    blocks[block] = new List<string>();
                }
                inFence = !inFence;
                spans.Add(new MdSpan(start, length, MdStyle.Mono | (isActive || label.Length == 0 ? 0 : MdStyle.Small), MdColor.Secondary));
                if (!isActive) spans.Add(new MdSpan(start + fence.Groups[1].Index, fence.Groups[1].Length, MdStyle.Hidden));
                lines.Add(line with { CodeBlock = block, IsFence = true, Language = label });
                continue;
            }
            if (inFence)
            {
                spans.Add(new MdSpan(start, length, MdStyle.Mono));
                foreach (var (offset, count, color) in SyntaxHighlighter.Colors(raw, language))
                {
                    spans.Add(new MdSpan(start + offset, count, MdStyle.None, color));
                }
                blocks[block].Add(raw);
                lines.Add(line with { CodeBlock = block, Language = language });
                continue;
            }
            lines.Add(StyleLine(spans, raw, line));
        }
        return new MdResult(lines, spans)
        {
            CodeBlocks = blocks.ToDictionary(pair => pair.Key, pair => string.Join("\n", pair.Value)),
        };
    }

    private static MdLine StyleLine(List<MdSpan> spans, string raw, MdLine line)
    {
        var start = line.Start;
        var active = line.IsActive;
        void Hide(int offset, int length)
        {
            if (!active && length > 0) spans.Add(new MdSpan(start + offset, length, MdStyle.Hidden));
        }
        void Dim(int offset, int length) => spans.Add(new MdSpan(start + offset, length, MdStyle.None, MdColor.Secondary));
        var contentStart = 0;

        if (Heading.Match(raw) is { Success: true } heading)
        {
            Dim(0, heading.Length);
            Hide(0, heading.Length);
            contentStart = heading.Length;
            line = line with { HeadingLevel = heading.Groups[1].Length };
        }
        else if (Check.Match(raw) is { Success: true } check)
        {
            var isDone = check.Groups[3].Value != " ";
            var boxStart = check.Groups[2].Index;
            Dim(boxStart, check.Length - boxStart);
            Hide(boxStart, check.Length - boxStart);
            var rest = raw.Length - check.Length;
            if (isDone && rest > 0) spans.Add(new MdSpan(start + check.Length, rest, MdStyle.Strike, MdColor.Secondary));
            contentStart = check.Length;
            line = line with
            {
                Symbol = isDone ? MdSymbol.Checked : MdSymbol.Unchecked,
                SymbolLength = check.Length,
                HangLength = check.Length,
                CheckIndex = check.Groups[3].Index,
            };
        }
        else if (Bullet.Match(raw) is { Success: true } bullet)
        {
            Dim(bullet.Groups[2].Index, 1);
            Hide(bullet.Groups[2].Index, bullet.Length - bullet.Groups[2].Index);
            contentStart = bullet.Length;
            line = line with { Symbol = MdSymbol.Bullet, SymbolLength = bullet.Length, HangLength = bullet.Length };
        }
        else if (Numbered.Match(raw) is { Success: true } numbered)
        {
            Dim(0, numbered.Length);
            contentStart = numbered.Length;
            line = line with { IsNumbered = true, HangLength = numbered.Length };
        }
        else if (Quote.Match(raw) is { Success: true } quote)
        {
            Dim(0, quote.Length);
            Hide(0, quote.Length);
            spans.Add(new MdSpan(start + quote.Length, raw.Length - quote.Length, MdStyle.None, MdColor.Secondary));
            contentStart = quote.Length;
            line = line with { IsQuote = true, HangLength = quote.Length };
        }
        else if (Rule.IsMatch(raw))
        {
            spans.Add(new MdSpan(start, raw.Length, active ? MdStyle.None : MdStyle.Strike, MdColor.Tertiary));
            return line with { IsRule = true };
        }

        if (contentStart >= raw.Length) return line;
        var content = raw[contentStart..];
        if (ImagePattern.Match(content) is { Success: true } image && image.Index == 0 && image.Length == content.TrimEnd().Length)
        {
            var source = image.Groups[2].Value;
            Hide(contentStart, content.Length);
            return line with { ImageSource = source, ImageAlt = image.Groups[1].Value };
        }

        var codeRanges = new List<(int Start, int End)>();
        foreach (Match match in InlineCode.Matches(content))
        {
            var at = contentStart + match.Index;
            codeRanges.Add((at, at + match.Length));
            spans.Add(new MdSpan(start + at + 1, match.Length - 2, MdStyle.Code));
            foreach (var marker in new[] { at, at + match.Length - 1 })
            {
                Dim(marker, 1);
                Hide(marker, 1);
            }
        }
        bool OutsideCode(int at, int length) => !codeRanges.Any(range => at < range.End && at + length > range.Start);
        void Markers(Match match, int inner)
        {
            var at = contentStart + match.Index;
            var body = match.Groups[inner];
            var bodyAt = contentStart + body.Index;
            foreach (var (offset, count) in new[] { (at, bodyAt - at), (bodyAt + body.Length, at + match.Length - bodyAt - body.Length) })
            {
                Dim(offset, count);
                Hide(offset, count);
            }
        }

        foreach (Match match in BoldPattern.Matches(content))
        {
            if (!OutsideCode(contentStart + match.Index, match.Length)) continue;
            spans.Add(new MdSpan(start + contentStart + match.Groups[2].Index, match.Groups[2].Length, MdStyle.Bold));
            Markers(match, 2);
        }
        foreach (Match match in ItalicPattern.Matches(content))
        {
            if (!OutsideCode(contentStart + match.Index, match.Length)) continue;
            spans.Add(new MdSpan(start + contentStart + match.Groups[2].Index, match.Groups[2].Length, MdStyle.Italic));
            Markers(match, 2);
        }
        foreach (Match match in StrikePattern.Matches(content))
        {
            if (!OutsideCode(contentStart + match.Index, match.Length)) continue;
            spans.Add(new MdSpan(start + contentStart + match.Groups[1].Index, match.Groups[1].Length, MdStyle.Strike));
            Markers(match, 1);
        }
        var imageRanges = new List<(int Start, int End)>();
        foreach (Match match in ImagePattern.Matches(content))
        {
            if (!OutsideCode(contentStart + match.Index, match.Length)) continue;
            var at = contentStart + match.Index;
            imageRanges.Add((at, at + match.Length));
            var alt = match.Groups[1];
            if (alt.Length > 0)
            {
                spans.Add(new MdSpan(start + contentStart + alt.Index, alt.Length, MdStyle.None, MdColor.Secondary));
            }
            Hide(at, 2);
            Dim(at, 2);
            var afterAlt = contentStart + alt.Index + alt.Length;
            Hide(afterAlt, at + match.Length - afterAlt);
            Dim(afterAlt, at + match.Length - afterAlt);
        }
        bool OutsideImage(int at, int length) => !imageRanges.Any(range => at < range.End && at + length > range.Start);
        var linkRanges = new List<(int Start, int End)>();
        foreach (Match match in LinkPattern.Matches(content))
        {
            var at = contentStart + match.Index;
            if (!OutsideCode(at, match.Length) || !OutsideImage(at, match.Length)) continue;
            linkRanges.Add((at, at + match.Length));
            var label = match.Groups[1];
            var target = match.Groups[2].Value;
            var link = Uri.TryCreate(target, UriKind.Absolute, out _) ? target : null;
            spans.Add(new MdSpan(start + contentStart + label.Index, label.Length, MdStyle.None, MdColor.Link, link));
            var labelEnd = contentStart + label.Index + label.Length;
            foreach (var (offset, count) in new[] { (at, 1), (labelEnd, at + match.Length - labelEnd) })
            {
                Dim(offset, count);
                Hide(offset, count);
            }
        }
        foreach (Match match in BareUrl.Matches(content))
        {
            var at = contentStart + match.Index;
            if (!OutsideCode(at, match.Length) || !OutsideImage(at, match.Length)) continue;
            if (linkRanges.Any(range => at < range.End && at + match.Length > range.Start)) continue;
            var target = match.Value.TrimEnd('.', ',', ';', ':', ')', ']');
            if (target.Length == 0) continue;
            spans.Add(new MdSpan(start + at, target.Length, MdStyle.None, MdColor.Link, target));
        }
        return line;
    }

    public static string SetHeading(string line, int level)
    {
        var body = Heading.Replace(line, "");
        if (level <= 0) return body;
        return new string('#', Math.Clamp(level, 1, 3)) + " " + body;
    }

    public static string SetList(string line, string marker)
    {
        var indent = new string(line.TakeWhile(char.IsWhiteSpace).ToArray());
        var body = line[indent.Length..];
        if (Check.IsMatch(body)) body = Check.Replace(body, "", 1);
        else if (Bullet.IsMatch(body)) body = Bullet.Replace(body, "", 1);
        else if (Numbered.IsMatch(body)) body = Numbered.Replace(body, "", 1);
        if (body.StartsWith(marker, StringComparison.Ordinal)) return indent + body;
        return indent + marker + body;
    }

    public static string LinkMarkup(string label, string url)
    {
        var text = string.IsNullOrWhiteSpace(label) ? url : label;
        return $"[{text}]({url.Trim()})";
    }

    public static string ImageMarkup(string alt, string source) => $"![{alt}]({source.Trim()})";

    public static List<(int Start, int Length, string Alt, string Source)> Images(string text, int from, int to)
    {
        var found = new List<(int Start, int Length, string Alt, string Source)>();
        if (to <= from || from < 0 || to > text.Length) return found;
        var slice = text[from..to];
        var code = new List<(int Start, int End)>();
        foreach (Match match in InlineCode.Matches(slice))
        {
            code.Add((from + match.Index, from + match.Index + match.Length));
        }
        foreach (Match match in ImagePattern.Matches(slice))
        {
            var start = from + match.Index;
            var end = start + match.Length;
            if (code.Any(range => start < range.End && end > range.Start)) continue;
            found.Add((start, match.Length, match.Groups[1].Value, match.Groups[2].Value));
        }
        return found;
    }

    public static string ToggleCheck(string text, int lineStart, int checkIndex)
    {
        var at = lineStart + checkIndex;
        if (at < 1 || at + 1 >= text.Length) return text;
        if (text[at - 1] != '[' || text[at + 1] != ']') return text;
        var current = text[at];
        if (current is not (' ' or 'x' or 'X')) return text;
        var replacement = current == ' ' ? 'x' : ' ';
        return string.Concat(text.AsSpan(0, at), replacement.ToString(), text.AsSpan(at + 1));
    }

    public static (string Text, int SelectionStart, int SelectionLength) Wrap(string text, int start, int length, string marker)
    {
        start = Math.Clamp(start, 0, text.Length);
        length = Math.Clamp(length, 0, text.Length - start);
        var selected = text.Substring(start, length);
        var result = string.Concat(text.AsSpan(0, start), marker + selected + marker, text.AsSpan(start + length));
        return (result, start + marker.Length, length);
    }
}

public static class SyntaxHighlighter
{
    private sealed record Language(HashSet<string> Keywords, bool CaseInsensitive, string[] LineComments, Regex? Keys, bool Tags);

    private static HashSet<string> Words(string list) => list.Split(' ').ToHashSet();
    private static readonly string[] CLike = { "//" };

    private static readonly Dictionary<string, Language> Languages = BuildLanguages();

    private static Dictionary<string, Language> BuildLanguages()
    {
        Language L(string words, string[]? comments = null, bool insensitive = false, string? keys = null, bool tags = false) =>
            new(Words(words), insensitive, comments ?? Array.Empty<string>(), keys is null ? null : new Regex(keys), tags);
        var swift = L("let var func if else guard return struct class enum protocol extension import for in while repeat switch case default break continue true false nil self Self init deinit throw throws rethrows try catch async await static private public internal fileprivate open some any where as is inout mutating final override lazy weak defer do", CLike);
        var script = L("const let var function return if else for of in while do switch case default break continue new class extends import from export as async await try catch finally throw true false null undefined this typeof instanceof interface type enum implements readonly public private protected static yield delete void", CLike);
        var python = L("def class return if elif else for while in import from as with try except finally raise True False None and or not is lambda yield pass break continue async await global nonlocal assert del self", new[] { "#" });
        var go = L("func package import var const type struct interface map chan go defer return if else for range switch case default break continue fallthrough select nil true false", CLike);
        var rust = L("fn let mut pub struct enum impl trait use mod match if else for while loop return true false self Self as ref where async await crate super const static move dyn unsafe type in break continue", CLike);
        var jvm = L("public private protected class interface extends implements static final abstract void int long double float boolean char byte short new return if else for while do switch case default break continue try catch finally throw throws import package true false null this super fun val var object when is in out data sealed override open companion suspend", CLike);
        var c = L("int long short char float double void unsigned signed const static struct union enum typedef return if else for while do switch case default break continue sizeof include define class public private protected virtual template typename namespace using new delete true false nullptr auto", CLike);
        var ruby = L("def end class module if elsif else unless do while until for in return require require_relative true false nil self yield begin rescue ensure then case when attr_accessor", new[] { "#" });
        var shell = L("if then else elif fi for do done while until case esac function return export local in echo cd exit source set unset readonly", new[] { "#" });
        var sql = L("select from where insert into update set delete create table alter drop join left right inner outer full on as and or not null is in order by group having limit offset values primary key foreign references distinct union all case when then else end count sum avg min max", new[] { "--" }, insensitive: true);
        var yaml = L("true false null yes no on off", new[] { "#" }, keys: @"^\s*-?\s*([\w.-]+)\s*:");
        var json = L("true false null", keys: "(\"[^\"\\n]*\")\\s*:");
        var css = L("", keys: @"([\w-]+)\s*:");
        var html = L("", tags: true);
        return new Dictionary<string, Language>
        {
            ["swift"] = swift, ["js"] = script, ["javascript"] = script, ["ts"] = script, ["typescript"] = script, ["jsx"] = script, ["tsx"] = script,
            ["python"] = python, ["py"] = python, ["go"] = go, ["golang"] = go, ["rust"] = rust, ["rs"] = rust,
            ["java"] = jvm, ["kotlin"] = jvm, ["kt"] = jvm, ["scala"] = jvm, ["c"] = c, ["cpp"] = c, ["c++"] = c, ["h"] = c, ["objc"] = c, ["cs"] = jvm, ["csharp"] = jvm,
            ["ruby"] = ruby, ["rb"] = ruby, ["sh"] = shell, ["bash"] = shell, ["zsh"] = shell, ["shell"] = shell, ["console"] = shell,
            ["powershell"] = shell, ["ps1"] = shell,
            ["sql"] = sql, ["yaml"] = yaml, ["yml"] = yaml, ["json"] = json, ["css"] = css, ["scss"] = css,
            ["html"] = html, ["xml"] = html, ["svg"] = html, ["vue"] = html, ["xaml"] = html,
        };
    }

    private static readonly Regex StringPattern = new("\"(?:[^\"\\\\\\n]|\\\\.)*\"|'(?:[^'\\\\\\n]|\\\\.)*'|`[^`\\n]*`");
    private static readonly Regex NumberPattern = new(@"\b\d+(?:\.\d+)?\b");
    private static readonly Regex WordPattern = new(@"\b[A-Za-z_][A-Za-z0-9_]*\b");
    private static readonly Regex TagPattern = new(@"</?([\w:-]+)|/?>");
    private static readonly Regex AttributePattern = new(@"\s([\w:-]+)=");
    private static readonly Regex HtmlComment = new(@"<!--.*?(-->|$)");
    private static readonly Language Fallback = new(new HashSet<string>(), false, new[] { "//", "#" }, null, false);

    public static List<(int Offset, int Length, MdColor Color)> Colors(string line, string languageName)
    {
        var language = Languages.TryGetValue(languageName, out var known) ? known : Fallback;
        var colors = new List<(int, int, MdColor)>();
        foreach (Match match in NumberPattern.Matches(line)) colors.Add((match.Index, match.Length, MdColor.Purple));
        foreach (Match match in WordPattern.Matches(line))
        {
            var token = match.Value;
            if (language.Keywords.Contains(language.CaseInsensitive ? token.ToLowerInvariant() : token))
            {
                colors.Add((match.Index, match.Length, MdColor.Pink));
            }
            else if (char.IsUpper(token[0]) && !language.CaseInsensitive && !language.Tags)
            {
                colors.Add((match.Index, match.Length, MdColor.Teal));
            }
        }
        if (language.Tags)
        {
            foreach (Match match in TagPattern.Matches(line)) colors.Add((match.Index, match.Length, MdColor.Blue));
            foreach (Match match in AttributePattern.Matches(line)) colors.Add((match.Groups[1].Index, match.Groups[1].Length, MdColor.Orange));
        }
        if (language.Keys is { } keys)
        {
            foreach (Match match in keys.Matches(line)) colors.Add((match.Groups[1].Index, match.Groups[1].Length, MdColor.Teal));
        }
        var strings = StringPattern.Matches(line).Select(match => (match.Index, match.Length)).ToList();
        foreach (var (index, length) in strings) colors.Add((index, length, MdColor.Red));

        foreach (var marker in language.LineComments)
        {
            var from = 0;
            while (from <= line.Length)
            {
                var found = line.IndexOf(marker, from, StringComparison.Ordinal);
                if (found < 0) break;
                if (!strings.Any(range => found >= range.Index && found < range.Index + range.Length))
                {
                    colors.Add((found, line.Length - found, MdColor.Secondary));
                    break;
                }
                from = found + marker.Length;
            }
        }
        if (language.Tags)
        {
            foreach (Match match in HtmlComment.Matches(line)) colors.Add((match.Index, match.Length, MdColor.Secondary));
        }
        return colors;
    }
}
