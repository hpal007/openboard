using System.Globalization;
using OpenBoard.Core;
using Xunit;

[assembly: CollectionBehavior(DisableTestParallelization = true)]

namespace OpenBoard.Core.Tests;

public class LocalizationTests : IDisposable
{
    private static bool Installed(string tag) => L10n.Supported.Any(option => option.Tag == tag);

    public LocalizationTests()
    {
        L10n.ApplySetting("en");
        L10n.ClearMissingKeys();
    }

    [Fact]
    public void SimplifiedChineseFollowsWindowsRegionAndExplicitChoice()
    {
        Assert.Equal(Installed("zh-Hans") ? "zh-Hans" : "en", L10n.ResolveTag("system", CultureInfo.GetCultureInfo("zh-CN")));
        Assert.Equal("zh-Hans", L10n.MatchLanguage("zh-SG"));
        Assert.Equal("en", L10n.ResolveTag("zh-TW"));
        if (!Installed("zh-Hans")) return;
        L10n.ApplySetting("zh-Hans");
        Assert.Equal("本周到期", L10n.Get("Home_DueThisWeek"));
        Assert.Equal("2026年12月26日", Day.ShortDate(new DateTime(2026, 12, 26), false));
        Assert.Equal(PluralCategory.Other, L10n.SelectPluralCategory("zh", 1));
    }

    public void Dispose()
    {
        L10n.ApplySetting("en");
        L10n.ClearMissingKeys();
    }

    [Fact]
    public void AllLocaleResourcesMatchEnglishKeysAndPlaceholders()
    {
        var english = L10n.ReadResourceSet(CultureInfo.InvariantCulture);
        Assert.NotEmpty(english);

        foreach (var tag in new[] { "ar", "es", "zh-Hans", "pt-BR", "vi", "uk", "de", "fr", "ja", "ko" })
        {
            var localized = L10n.ReadResourceSet(CultureInfo.GetCultureInfo(tag));
            Assert.Equal(Installed(tag), localized.Count > 0);
            if (localized.Count == 0) continue;
            var missing = english.Keys.Except(localized.Keys, StringComparer.Ordinal).OrderBy(k => k).ToList();
            var extra = localized.Keys.Except(english.Keys, StringComparer.Ordinal).OrderBy(k => k).ToList();
            Assert.True(missing.Count == 0, $"{tag} is missing keys: {string.Join(", ", missing)}");
            Assert.True(extra.Count == 0, $"{tag} has extra keys: {string.Join(", ", extra)}");

            foreach (var (key, enValue) in english)
            {
                var locValue = localized[key];
                Assert.DoesNotContain("??", locValue);
                Assert.False(string.IsNullOrWhiteSpace(locValue), $"{tag}:{key} is blank");
                var enPlaceholders = L10n.Placeholders(enValue);
                var locPlaceholders = L10n.Placeholders(locValue);
                var isPluralVariant = key.EndsWith("_Zero", StringComparison.Ordinal) ||
                    key.EndsWith("_One", StringComparison.Ordinal) ||
                    key.EndsWith("_Two", StringComparison.Ordinal);
                var valid = isPluralVariant
                    ? locPlaceholders.IsSubsetOf(enPlaceholders)
                    : enPlaceholders.SetEquals(locPlaceholders);
                Assert.True(valid,
                    $"{tag}:{key} placeholders [{string.Join(",", locPlaceholders)}] do not match en [{string.Join(",", enPlaceholders)}]");
            }
        }
    }

    [Fact]
    public void ArabicCldrPluralRulesCoverAllSixCategories()
    {
        Assert.Equal(PluralCategory.Zero, L10n.SelectPluralCategory("ar", 0));
        Assert.Equal(PluralCategory.One, L10n.SelectPluralCategory("ar", 1));
        Assert.Equal(PluralCategory.Two, L10n.SelectPluralCategory("ar", 2));
        Assert.Equal(PluralCategory.Few, L10n.SelectPluralCategory("ar", 3));
        Assert.Equal(PluralCategory.Few, L10n.SelectPluralCategory("ar", 10));
        Assert.Equal(PluralCategory.Many, L10n.SelectPluralCategory("ar", 11));
        Assert.Equal(PluralCategory.Many, L10n.SelectPluralCategory("ar", 99));
        Assert.Equal(PluralCategory.Other, L10n.SelectPluralCategory("ar", 100));
        Assert.Equal(PluralCategory.Other, L10n.SelectPluralCategory("ar", 101));
        Assert.Equal(PluralCategory.Few, L10n.SelectPluralCategory("ar", 103));
        Assert.Equal(PluralCategory.Many, L10n.SelectPluralCategory("ar", 111));

        if (!Installed("ar")) return;
        L10n.ApplySetting("ar");
        Assert.True(L10n.IsRtl);
        Assert.Equal("منذ دقيقة واحدة", L10n.Plural("TimeAgo_Minute", 1));
        Assert.Equal("منذ دقيقتين", L10n.Plural("TimeAgo_Minute", 2));
        Assert.Equal("منذ 5 دقائق", L10n.Plural("TimeAgo_Minute", 5));
        Assert.Equal("منذ 15 دقيقة", L10n.Plural("TimeAgo_Minute", 15));
        Assert.Equal("عنصر واحد", L10n.Plural("Count_Item", 1));
        Assert.Equal("عنصران", L10n.Plural("Count_Item", 2));
        Assert.Equal("4 عناصر", L10n.Plural("Count_Item", 4));
        Assert.Equal("12 عنصرًا", L10n.Plural("Count_Item", 12));
        Assert.Empty(L10n.MissingKeys);
    }

    [Fact]
    public void BidiIsolationWrapsTechnicalTokensOnlyInRtl()
    {
        L10n.ApplySetting("en");
        Assert.False(L10n.IsRtl);
        Assert.Equal("WEB-12", L10n.Ltr("WEB-12"));
        Assert.Equal("\uE76C", L10n.Chevron(forward: true));
        Assert.Equal("›", L10n.BreadcrumbSeparator);

        L10n.ApplySetting(L10n.PseudoRtlTag);
        Assert.True(L10n.IsRtl);
        Assert.Equal("\u2066WEB-12\u2069", L10n.Ltr("WEB-12"));
        Assert.Equal("\uE76B", L10n.Chevron(forward: true));
        Assert.Equal("‹", L10n.BreadcrumbSeparator);
        Assert.Equal(true, L10n.DetectRtlContent("مرحبا بالعالم"));
        Assert.Equal(false, L10n.DetectRtlContent("Draft the bio"));
        Assert.Null(L10n.DetectRtlContent("12345 ---"));
    }

    [Fact]
    public void PseudoLocalesExpandTextAndPreservePlaceholders()
    {
        L10n.ApplySetting(L10n.PseudoLtrTag);
        Assert.False(L10n.IsRtl);
        Assert.True(L10n.IsPseudo);
        var expanded = L10n.Format("Project_CompleteRatio", 3, 10);
        Assert.Contains("3", expanded);
        Assert.Contains("10", expanded);
        Assert.StartsWith("[", expanded);
        Assert.EndsWith("]", expanded);

        L10n.ApplySetting(L10n.PseudoRtlTag);
        Assert.True(L10n.IsRtl);
        Assert.True(L10n.IsPseudo);
        Assert.Equal("\u2066OBD-82\u2069", L10n.Ltr("OBD-82"));
    }

    [Fact]
    public void LocalizedSettingsAndCommandsMatchNativeAndEnglishQueries()
    {
        if (Installed("ar"))
        {
            L10n.ApplySetting("ar");
            Assert.Contains(SettingEntry.Matching("اللغة"), entry => entry.Id == SettingKey.AppLanguage);
            Assert.Contains(SettingEntry.Matching("language"), entry => entry.Id == SettingKey.AppLanguage);
            Assert.Contains(SettingEntry.Matching("backup"), entry => entry.Id == SettingKey.AutomaticBackups);
            Assert.Contains(SettingEntry.Matching("النسخ"), entry => entry.Id == SettingKey.AutomaticBackups);
        }

        if (Installed("es"))
        {
            L10n.ApplySetting("es");
            Assert.False(L10n.IsRtl);
            Assert.Contains(SettingEntry.Matching("idioma"), entry => entry.Id == SettingKey.AppLanguage);
            Assert.Contains(SettingEntry.Matching("copia"), entry => entry.Id == SettingKey.AutomaticBackups);
            Assert.Equal("Nueva tarea", L10n.Get("Board_NewTask"));
            Assert.Equal("Tablero", ProjectTab.WorkItems.Title());
        }
    }

    [Fact]
    public void SystemLanguageResolutionMapsRegionalCulturesAndFallsBackToEnglish()
    {
        Assert.Equal(Installed("ar") ? "ar" : "en", L10n.ResolveTag("system", CultureInfo.GetCultureInfo("ar-EG")));
        Assert.Equal(Installed("es") ? "es" : "en", L10n.ResolveTag("system", CultureInfo.GetCultureInfo("es-MX")));
        Assert.Equal("en", L10n.ResolveTag("system", CultureInfo.GetCultureInfo("it-IT")));
        Assert.Equal("ar", L10n.MatchLanguage("ar-SA"));
        Assert.Equal("es", L10n.MatchLanguage("es-ES"));
        Assert.Equal("en", L10n.ResolveTag("unknown"));
    }

    [Theory]
    [InlineData("pt-BR", "pt-PT", "Cancelar", "13 dez")]
    [InlineData("de", "de-DE", "Abbrechen", "13. Dez.")]
    [InlineData("fr", "fr-FR", "Annuler", "13 déc.")]
    [InlineData("ja", "ja-JP", "キャンセル", "12月13日")]
    [InlineData("ko", "ko-KR", "취소", "12월 13일")]
    [InlineData("vi", "vi-VN", "Hủy", "13 thg 12")]
    [InlineData("uk", "uk-UA", "Скасувати", "13 груд")]
    public void AddedLanguagesFollowWindowsAndShowTheirTexts(string tag, string region, string cancel, string date)
    {
        Assert.Contains(L10n.Supported, option => option.Tag == tag);
        Assert.Equal(tag, L10n.ResolveTag("system", CultureInfo.GetCultureInfo(region)));
        L10n.ApplySetting(tag, region: CultureInfo.GetCultureInfo("en-GB"));
        Assert.Equal(tag, L10n.CurrentTag);
        Assert.False(L10n.IsRtl);
        Assert.Equal(cancel, L10n.Get("Common_Cancel"));
        Assert.StartsWith(date, Day.ShortDate(new DateTime(DateTime.Today.Year, 12, 13)), StringComparison.OrdinalIgnoreCase);
        Assert.Empty(L10n.MissingKeys);
    }

    [Fact]
    public void TheLanguageSettingListsEachLanguageOnce()
    {
        var tags = L10n.Supported.Select(option => option.Tag).ToList();
        Assert.Equal(new[] { "system", "en", "ar", "de", "es", "fr", "pt-BR", "vi", "uk", "ko", "ja", "zh-Hans" }, tags);
        Assert.Equal(tags.Count, L10n.Supported.Select(L10n.OptionLabel).Distinct().Count());
    }

    [Fact]
    public void FrenchCountsZeroAsOne()
    {
        Assert.Equal(PluralCategory.One, L10n.SelectPluralCategory("fr", 0));
        Assert.Equal(PluralCategory.One, L10n.SelectPluralCategory("fr", 1));
        Assert.Equal(PluralCategory.Other, L10n.SelectPluralCategory("fr", 2));
    }

    [Fact]
    public void UkrainianCountsHaveThreeForms()
    {
        L10n.ApplySetting("uk");
        var shown = new long[] { 0, 1, 2, 5, 11, 12, 21, 24, 111 }.Select(count => L10n.Plural("Count_Item", count));
        Assert.Equal(new[]
        {
            "0 елементів", "1 елемент", "2 елементи", "5 елементів", "11 елементів", "12 елементів", "21 елемент",
            "24 елементи", "111 елементів",
        }, shown);
        Assert.Empty(L10n.MissingKeys);
    }

    [Fact]
    public void SystemLanguageRestoresInitialSystemCultureAfterOverrides()
    {
        var expected = L10n.ResolveTag("system", L10n.SystemCulture);
        L10n.ApplySetting(L10n.PseudoRtlTag);
        Assert.True(L10n.IsRtl);
        L10n.ApplySetting("system");
        Assert.Equal(expected, L10n.CurrentTag);
    }

    [Theory]
    [InlineData("de-DE", "17:30", "13.12.2026", "{day.integer(2)}.{month.integer(2)}.{year.full}")]
    [InlineData("fr-FR", "17:30", "13/12/2026", "{day.integer(2)}/{month.integer(2)}/{year.full}")]
    [InlineData("en-GB", "17:30", "13/12/2026", "{day.integer(2)}/{month.integer(2)}/{year.full}")]
    [InlineData("en-US", "5:30 PM", "12/13/2026", "{month.integer}/{day.integer}/{year.full}")]
    public void DatesAndTimesKeepTheRegionsFormatInEveryLanguage(string region, string time, string date, string picker)
    {
        var culture = CultureInfo.GetCultureInfo(region);
        var moment = new DateTime(2026, 12, 13, 17, 30, 0);
        foreach (var setting in new[] { "system", "en" })
        {
            L10n.ApplySetting(setting, CultureInfo.GetCultureInfo("en-US"), culture);
            Assert.Equal("en", L10n.CurrentTag);
            // ICU may put a narrow no-break space before PM.
            Assert.Equal(time, moment.ToString("t", L10n.FormatCulture).Replace('\u202f', ' '));
            Assert.Equal(date, moment.ToString("d", L10n.FormatCulture));
            Assert.Equal(picker, L10n.DatePickerFormat);
            Assert.Equal(region == "en-US" ? "Dec 13, 2026" : "13 Dec 2026", Day.ShortDate(moment, includeYearIfDifferent: false));
            Assert.Equal(culture.DateTimeFormat.FirstDayOfWeek, L10n.FormatCulture.DateTimeFormat.FirstDayOfWeek);
            Assert.Equal(L10n.FormatCulture, CultureInfo.CurrentCulture);
        }
        L10n.ApplySetting("en");
    }

    [Theory]
    [InlineData("en", "de-DE", "Sunday, 13 December 2026")]
    [InlineData("en", "es-ES", "Sunday, 13 December 2026")]
    [InlineData("en", "en-US", "Sunday, December 13, 2026")]
    [InlineData("en", "zh-CN", "Sunday, December 13, 2026")]
    [InlineData("es", "en-US", null)]
    [InlineData("zh-Hans", "de-DE", null)]
    public void LongDatesTakeTheRegionsOrderButNotItsWords(string language, string region, string? expected)
    {
        // Straight from the cultures, so it covers languages whose texts aren't installed yet.
        // Without an expected date, the language's own long date stays.
        var own = CultureInfo.GetCultureInfo(language);
        var moment = new DateTime(2026, 12, 13);
        Assert.Equal(expected ?? moment.ToString("D", own), moment.ToString("D", L10n.ForRegion(own, CultureInfo.GetCultureInfo(region))));
    }

    [Fact]
    public void HistoryValuesAndShortDatesFollowInstalledLanguages()
    {
        var sample = new DateTime(DateTime.Today.Year, 12, 13);

        if (Installed("ar"))
        {
            L10n.ApplySetting("ar", CultureInfo.GetCultureInfo("ar"), CultureInfo.GetCultureInfo("en-GB"));
            Assert.Equal("مرتفعة", Names.HistoryValue("priority", "High"));
            Assert.Equal("ميزة", Names.HistoryValue("type", "Feature"));
            Assert.Equal($"\u2066claude\u2069 · {AgentSession.Working.Title()}", Names.HistoryValue("agent", "claude · Working"));
            Assert.Equal(AgentSession.Working.Title(), Names.HistoryValue("agent_session", "working"));
            Assert.NotEqual("Working", AgentSession.Working.Title());
            Assert.StartsWith("13 ", Day.ShortDate(sample));
            Assert.Equal(Day.ShortDate(new DateTime(2026, 12, 13), includeYearIfDifferent: false), Names.HistoryValue("due date", "2026-12-13"));
        }

        if (Installed("es"))
        {
            L10n.ApplySetting("es", CultureInfo.GetCultureInfo("es"), CultureInfo.GetCultureInfo("en-GB"));
            Assert.Equal("Alta", Names.HistoryValue("priority", "High"));
            Assert.Equal("Función", Names.HistoryValue("type", "Feature"));
            Assert.Equal($"claude · {AgentSession.Working.Title()}", Names.HistoryValue("agent", "claude · Working"));
            Assert.NotEqual("Working", AgentSession.Working.Title());
            Assert.StartsWith("13 ", Day.ShortDate(sample));
        }

        if (Installed("zh-Hans"))
        {
            L10n.ApplySetting("zh-Hans");
            Assert.Equal("已删除", Names.HistoryTitle("deleted"));
            Assert.Equal("智能体", Names.HistoryTitle("agent_session"));
        }

        L10n.ApplySetting("en", CultureInfo.GetCultureInfo("en-US"), CultureInfo.GetCultureInfo("en-US"));
        Assert.Equal("High", Names.HistoryValue("priority", "High"));
        Assert.Equal("Deleted", Names.HistoryTitle("deleted"));
        Assert.Equal("Agent", Names.HistoryTitle("agent_session"));
        Assert.Equal("Dec 13", Day.ShortDate(sample));
        L10n.ApplySetting("en");
    }

    [Fact]
    public void DetectRtlContentIgnoresArabicIndicDigitsAndPunctuationBeforeLatin()
    {
        Assert.Equal(false, L10n.DetectRtlContent("١٢٣ Hello world"));
        Assert.Equal(false, L10n.DetectRtlContent("،؟ Test 123"));
        Assert.Equal(true, L10n.DetectRtlContent("١٢٣ مرحبا"));
        Assert.Null(L10n.DetectRtlContent("١٢٣ ٤٥٦ ،؟"));
    }

    [Fact]
    public void MoveLaneLabelsMatchVisualDirectionInPseudoRtl()
    {
        L10n.ApplySetting("en");
        Assert.Equal("Move Left", L10n.MoveLaneLabel(forward: false));
        Assert.Equal("Move Right", L10n.MoveLaneLabel(forward: true));

        L10n.ApplySetting(L10n.PseudoLtrTag);
        Assert.Equal(L10n.Get("Board_MoveLaneBackward"), L10n.MoveLaneLabel(forward: false));
        Assert.Equal(L10n.Get("Board_MoveLaneForward"), L10n.MoveLaneLabel(forward: true));

        L10n.ApplySetting(L10n.PseudoRtlTag);
        Assert.Equal(L10n.Get("Board_MoveLaneForward"), L10n.MoveLaneLabel(forward: false));
        Assert.Equal(L10n.Get("Board_MoveLaneBackward"), L10n.MoveLaneLabel(forward: true));

        if (Installed("ar"))
        {
            L10n.ApplySetting("ar");
            Assert.Equal(L10n.Get("Board_MoveLaneBackward"), L10n.MoveLaneLabel(forward: false));
            Assert.Equal(L10n.Get("Board_MoveLaneForward"), L10n.MoveLaneLabel(forward: true));
        }
        L10n.ApplySetting("en");
    }
}
