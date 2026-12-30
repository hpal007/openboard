namespace OpenBoard.Core;

public static class Onboarding
{
    public const int CurrentVersion = 1;
    public const long DefaultProjectGrain = 25;

    public sealed record LaunchProfile(bool StoreExistedBeforeOpen, bool SettingsExistedBeforeLoad, bool IsSeededTest);

    public static LaunchProfile InspectBeforeOpen(string storePath, string settingsPath, bool isSeededTest) =>
        new(File.Exists(storePath), File.Exists(settingsPath), isSeededTest);

    public static bool ShouldShowWelcome(LaunchProfile profile, AppSettings settings, IReadOnlyList<Project> allProjects) =>
        !profile.IsSeededTest &&
        !profile.StoreExistedBeforeOpen &&
        !profile.SettingsExistedBeforeLoad &&
        allProjects.Count == 0 &&
        settings.Double(SettingKey.OnboardingVersion) < CurrentVersion;

    public static long DefaultThemeGrain(bool supportsGrain) => supportsGrain ? DefaultProjectGrain : 0;
}
