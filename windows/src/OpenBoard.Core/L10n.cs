using System.Collections.Concurrent;
using System.Globalization;
using System.Resources;
using System.Text;
using System.Text.RegularExpressions;

namespace OpenBoard.Core;

public sealed record AppLanguageOption(string Tag, string NativeName, bool IsRtl);

public enum PluralCategory { Zero, One, Two, Few, Many, Other }

public static class L10n
{
    public const string SystemTag = "system";
    public const string PseudoLtrTag = "qps-ploc";
    public const string PseudoRtlTag = "qps-plocm";

    private const char Lri = '\u2066';
    private const char Pdi = '\u2069';

    private static readonly ResourceManager Manager = new("OpenBoard.Core.Resources.Strings", typeof(L10n).Assembly);
    private static readonly Regex PlaceholderPattern = new(@"\{(\d+)(?:[^}]*)\}", RegexOptions.Compiled);
    private static readonly Regex DatePattern = new(@"d+|M+|y+|g+|['\u200e\u200f]", RegexOptions.Compiled);
    private static readonly ConcurrentDictionary<string, byte> MissingKeysMap = new(StringComparer.Ordinal);
    private static readonly CultureInfo EnglishCulture = CultureInfo.GetCultureInfo("en");
    private static readonly CultureInfo InitialSystemCulture = CultureInfo.CurrentUICulture;
    private static readonly CultureInfo InitialRegion = CultureInfo.CurrentCulture;

    public static readonly IReadOnlyList<AppLanguageOption> Supported = new[]
    {
        new AppLanguageOption(SystemTag, "", false),
        new AppLanguageOption("en", "English", false),
        new AppLanguageOption("ar", "العربية", true),
        new AppLanguageOption("de", "Deutsch", false),
        new AppLanguageOption("es", "Español", false),
        new AppLanguageOption("fr", "Français", false),
        new AppLanguageOption("pt-BR", "Português (Brasil)", false),
        new AppLanguageOption("vi", "Tiếng Việt", false),
        new AppLanguageOption("uk", "Українська", false),
        new AppLanguageOption("ko", "한국어", false),
        new AppLanguageOption("ja", "日本語", false),
        new AppLanguageOption("zh-Hans", "简体中文", false),
    }.Where(option => option.Tag is SystemTag or "en" ||
        Manager.GetResourceSet(CultureInfo.GetCultureInfo(option.Tag), true, false) is not null).ToArray();

    private static CultureInfo activeCulture = InitialSystemCulture;
    private static CultureInfo formatCulture = InitialRegion;
    private static string activeSetting = SystemTag;
    private static string resolvedTag = ResolveTag(SystemTag, InitialSystemCulture);
    private static bool pseudoLtr;
    private static bool pseudoRtl;

    public static event Action? Changed;

    public static string SettingTag => activeSetting;
    public static string CurrentTag => resolvedTag;
    public static CultureInfo Culture => activeCulture;
    /// For dates and times: words in the app's language, the clock and date order of the user's region.
    public static CultureInfo FormatCulture => formatCulture;
    public static CultureInfo SystemCulture => InitialSystemCulture;
    public static bool IsRtl => pseudoRtl || activeCulture.TextInfo.IsRightToLeft;
    public static bool IsPseudo => pseudoLtr || pseudoRtl;
    public static string BreadcrumbSeparator => IsRtl ? "‹" : "›";
    public static IReadOnlyCollection<string> MissingKeys => MissingKeysMap.Keys.ToArray();

    public static void ClearMissingKeys() => MissingKeysMap.Clear();

    public static string Chevron(bool forward = true) =>
        (forward ^ IsRtl) ? "\uE76C" : "\uE76B";

    public static string Arrow(bool forward = true) =>
        (forward ^ IsRtl) ? "\uE72A" : "\uE72B";

    /// Move-lane labels match the visual direction: real RTL locales translate Backward/Forward as
    /// right/left themselves, while pseudo-RTL reuses English strings and needs them swapped.
    public static string MoveLaneLabel(bool forward) =>
        Get((forward ^ (IsRtl && IsPseudo)) ? "Board_MoveLaneForward" : "Board_MoveLaneBackward");

    public static string OptionLabel(AppLanguageOption option) =>
        option.Tag == SystemTag ? Get("Setting_Language_System") : option.NativeName;

    public static string ResolveTag(string? setting, CultureInfo? systemCulture = null)
    {
        var raw = (setting ?? SystemTag).Trim();
        if (string.Equals(raw, PseudoLtrTag, StringComparison.OrdinalIgnoreCase)) return PseudoLtrTag;
        if (string.Equals(raw, PseudoRtlTag, StringComparison.OrdinalIgnoreCase)) return PseudoRtlTag;
        if (string.IsNullOrEmpty(raw) || string.Equals(raw, SystemTag, StringComparison.OrdinalIgnoreCase))
        {
            raw = (systemCulture ?? InitialSystemCulture).Name;
        }
        var tag = MatchLanguage(raw);
        return Supported.Any(option => option.Tag == tag) ? tag : "en";
    }

    internal static string MatchLanguage(string raw)
    {
        var lower = raw.ToLowerInvariant();
        if (lower is "zh-cn" or "zh-sg" or "zh-hans" || lower.StartsWith("zh-hans-", StringComparison.Ordinal)) return "zh-Hans";
        if (lower == "ar" || lower.StartsWith("ar-", StringComparison.Ordinal)) return "ar";
        if (lower == "es" || lower.StartsWith("es-", StringComparison.Ordinal)) return "es";
        if (lower == "pt" || lower.StartsWith("pt-", StringComparison.Ordinal)) return "pt-BR";
        if (lower == "vi" || lower.StartsWith("vi-", StringComparison.Ordinal)) return "vi";
        if (lower == "uk" || lower.StartsWith("uk-", StringComparison.Ordinal)) return "uk";
        if (lower == "de" || lower.StartsWith("de-", StringComparison.Ordinal)) return "de";
        if (lower == "fr" || lower.StartsWith("fr-", StringComparison.Ordinal)) return "fr";
        if (lower == "ja" || lower.StartsWith("ja-", StringComparison.Ordinal)) return "ja";
        if (lower == "ko" || lower.StartsWith("ko-", StringComparison.Ordinal)) return "ko";
        return "en";
    }

    /// The region itself when it speaks the language (en-GB for English), otherwise the language
    /// with the region's patterns, so English on a German PC still shows 17:30 and 13.12.2026.
    internal static CultureInfo ForRegion(CultureInfo language, CultureInfo region)
    {
        if (language.TwoLetterISOLanguageName == region.TwoLetterISOLanguageName) return region;
        var mixed = (CultureInfo)language.Clone();
        mixed.DateTimeFormat.ShortTimePattern = region.DateTimeFormat.ShortTimePattern;
        mixed.DateTimeFormat.LongTimePattern = region.DateTimeFormat.LongTimePattern;
        mixed.DateTimeFormat.ShortDatePattern = region.DateTimeFormat.ShortDatePattern;
        mixed.DateTimeFormat.FirstDayOfWeek = region.DateTimeFormat.FirstDayOfWeek;
        // The region's long date holds words of its own language ("13 de diciembre de 2026"), so only its
        // order crosses over, and only to English: the other languages write theirs in one order.
        if (language.TwoLetterISOLanguageName == "en" && DayComesFirst(region)) mixed.DateTimeFormat.LongDatePattern = "dddd, d MMMM yyyy";
        return mixed;
    }

    /// Whether a culture's short date has the day before the month.
    internal static bool DayComesFirst(CultureInfo culture)
    {
        var pattern = culture.DateTimeFormat.ShortDatePattern;
        var day = pattern.IndexOf('d');
        var month = pattern.IndexOf('M');
        return day >= 0 && month >= 0 ? day < month : culture.TwoLetterISOLanguageName is "ar" or "es";
    }

    /// The short date as a Windows date picker writes its format, like {day.integer(2)}.{month.integer(2)}.{year.full}.
    public static string DatePickerFormat => DatePattern.Replace(
        formatCulture.DateTimeFormat.ShortDatePattern, match => match.Value switch
        {
            "d" => "{day.integer}",
            "dd" => "{day.integer(2)}",
            "M" => "{month.integer}",
            "MM" => "{month.integer(2)}",
            "MMM" => "{month.abbreviated}",
            "MMMM" => "{month.full}",
            "y" or "yy" => "{year.abbreviated}",
            _ when match.Value[0] == 'y' => "{year.full}",
            _ => "",
        }).Trim();

    public static void ApplySetting(string? setting, CultureInfo? systemCulture = null, CultureInfo? region = null)
    {
        var normalized = string.IsNullOrWhiteSpace(setting) ? SystemTag : setting.Trim();
        var tag = ResolveTag(normalized, systemCulture);
        activeSetting = normalized;
        resolvedTag = tag;
        pseudoLtr = tag == PseudoLtrTag;
        pseudoRtl = tag == PseudoRtlTag;

        activeCulture = tag switch
        {
            PseudoLtrTag or PseudoRtlTag or "en" => EnglishCulture,
            _ => CultureInfo.GetCultureInfo(tag),
        };

        formatCulture = ForRegion(activeCulture, region ?? InitialRegion);
        CultureInfo.CurrentUICulture = activeCulture;
        CultureInfo.CurrentCulture = formatCulture;
        CultureInfo.DefaultThreadCurrentUICulture = activeCulture;
        CultureInfo.DefaultThreadCurrentCulture = formatCulture;
        Changed?.Invoke();
    }

    public static string Get(string key) => GetFor(key, activeCulture, pseudoLtr || pseudoRtl);

    public static string GetEnglish(string key) => GetFor(key, EnglishCulture, applyPseudo: false);

    private static string GetFor(string key, CultureInfo culture, bool applyPseudo)
    {
        var value = Manager.GetString(key, culture);
        if (value is null)
        {
            MissingKeysMap.TryAdd($"{culture.Name}:{key}", 0);
            value = Manager.GetString(key, EnglishCulture) ?? key;
        }
        return applyPseudo && key != "Common_AppName" ? PseudoLocalize(value) : value;
    }

    public static string Format(string key, params object?[] args) =>
        string.Format(activeCulture, Get(key), args);

    public static string Plural(string keyPrefix, long count, params object?[] extraArgs)
    {
        var category = SelectPluralCategory(activeCulture.TwoLetterISOLanguageName, count);
        var specificKey = $"{keyPrefix}_{category}";
        var fallbackKey = $"{keyPrefix}_Other";
        var template = Manager.GetString(specificKey, activeCulture)
            ?? Manager.GetString(fallbackKey, activeCulture)
            ?? Manager.GetString(specificKey, EnglishCulture)
            ?? Manager.GetString(fallbackKey, EnglishCulture);
        if (template is null)
        {
            MissingKeysMap.TryAdd($"{activeCulture.Name}:{specificKey}", 0);
            template = "{0}";
        }
        if (pseudoLtr || pseudoRtl) template = PseudoLocalize(template);
        if (extraArgs.Length == 0) return string.Format(activeCulture, template, count);
        var all = new object?[extraArgs.Length + 1];
        all[0] = count;
        Array.Copy(extraArgs, 0, all, 1, extraArgs.Length);
        return string.Format(activeCulture, template, all);
    }

    /// CLDR cardinal plural rules for supported languages (Arabic 6-form, Ukrainian 3-form, Japanese, Korean and Chinese other only, French singular for 0 too, the rest 2-form).
    public static PluralCategory SelectPluralCategory(string twoLetterIso, long count)
    {
        var n = Math.Abs(count);
        if (string.Equals(twoLetterIso, "ar", StringComparison.OrdinalIgnoreCase))
        {
            if (n == 0) return PluralCategory.Zero;
            if (n == 1) return PluralCategory.One;
            if (n == 2) return PluralCategory.Two;
            var mod100 = n % 100;
            if (mod100 is >= 3 and <= 10) return PluralCategory.Few;
            if (mod100 is >= 11 and <= 99) return PluralCategory.Many;
            return PluralCategory.Other;
        }
        if (twoLetterIso == "uk")
        {
            return (n % 10, n % 100) switch
            {
                (_, >= 11 and <= 14) => PluralCategory.Many,
                (1, _) => PluralCategory.One,
                (>= 2 and <= 4, _) => PluralCategory.Few,
                _ => PluralCategory.Many,
            };
        }
        if (twoLetterIso == "fr") return n <= 1 ? PluralCategory.One : PluralCategory.Other;
        if (twoLetterIso is "ja" or "ko" or "zh") return PluralCategory.Other;
        return n == 1 ? PluralCategory.One : PluralCategory.Other;
    }

    /// A title as it reads inside a sentence: lowercase, except that German writes nouns with a capital.
    public static string InsideSentence(string title) =>
        activeCulture.TwoLetterISOLanguageName == "de" ? title : title.ToLower(activeCulture);

    /// Isolates LTR-only technical strings (task IDs, git hashes, paths, commands, URLs) inside RTL contexts.
    public static string Ltr(string? text)
    {
        if (string.IsNullOrEmpty(text)) return "";
        return IsRtl ? $"{Lri}{text}{Pdi}" : text;
    }

    /// Detects whether user content begins with a strong RTL letter (Arabic/Hebrew/Syriac/Thaana) or LTR letter.
    public static bool? DetectRtlContent(ReadOnlySpan<char> text)
    {
        foreach (var ch in text)
        {
            if (!char.IsLetter(ch)) continue;
            if (ch is (>= '\u0590' and <= '\u08FF') or (>= '\uFB1D' and <= '\uFDFF') or (>= '\uFE70' and <= '\uFEFF'))
                return true;
            return false;
        }
        return null;
    }

    public static string Number(long value) => value.ToString("N0", activeCulture);

    public static string BadgeNumber(long value) => value.ToString("D", activeCulture);

    public static string Percent(double fraction) =>
        string.Format(activeCulture, "{0:0}%", Math.Round(fraction * 100));

    public static string PseudoLocalize(string input)
    {
        if (string.IsNullOrEmpty(input)) return input;
        var builder = new StringBuilder(input.Length + 16);
        builder.Append('[');
        var index = 0;
        foreach (Match match in PlaceholderPattern.Matches(input))
        {
            AppendAccented(builder, input.AsSpan(index, match.Index - index));
            builder.Append(match.Value);
            index = match.Index + match.Length;
        }
        AppendAccented(builder, input.AsSpan(index));
        var extra = Math.Max(3, (int)Math.Ceiling(input.Length * 0.35));
        builder.Append(' ');
        for (var i = 0; i < extra; i++) builder.Append('~');
        builder.Append(']');
        return builder.ToString();
    }

    private static void AppendAccented(StringBuilder builder, ReadOnlySpan<char> span)
    {
        foreach (var ch in span)
        {
            builder.Append(ch switch
            {
                'a' => 'á', 'A' => 'Á',
                'e' => 'é', 'E' => 'É',
                'i' => 'í', 'I' => 'Í',
                'o' => 'ó', 'O' => 'Ó',
                'u' => 'ú', 'U' => 'Ú',
                'n' => 'ñ', 'N' => 'Ñ',
                _ => ch,
            });
        }
    }

    internal static Dictionary<string, string> ReadResourceSet(CultureInfo culture)
    {
        var set = Manager.GetResourceSet(culture, createIfNotExists: true, tryParents: false);
        var map = new Dictionary<string, string>(StringComparer.Ordinal);
        if (set is null) return map;
        foreach (System.Collections.DictionaryEntry entry in set)
        {
            if (entry.Key is string key && entry.Value is string value)
                map[key] = value;
        }
        return map;
    }

    internal static HashSet<string> Placeholders(string text)
    {
        var set = new HashSet<string>(StringComparer.Ordinal);
        foreach (Match match in PlaceholderPattern.Matches(text)) set.Add(match.Groups[1].Value);
        return set;
    }
}
