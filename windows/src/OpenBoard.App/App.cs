using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Markup;
using Microsoft.UI.Xaml.XamlTypeInfo;
using OpenBoard.Core;

namespace OpenBoard.App;

public sealed class App : Application, IXamlMetadataProvider
{
    private readonly XamlControlsXamlMetaDataProvider provider = new();
    private MainWindow? window;

    public App()
    {
        UnhandledException += (_, e) =>
        {
            Program.Log($"unhandled: {e.Exception}");
            if (window is not null)
            {
                e.Handled = true;
                window.ShowError(e.Exception.Message);
            }
        };
    }

    public IXamlType GetXamlType(Type type) => provider.GetXamlType(type);
    public IXamlType GetXamlType(string fullName) => provider.GetXamlType(fullName);
    public XmlnsDefinition[] GetXmlnsDefinitions() => provider.GetXmlnsDefinitions();

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        Resources.MergedDictionaries.Add(new XamlControlsResources());
        var launch = Program.Launch;
        var settings = launch.LoadSettings();
        Accent.Apply(Resources, settings);
        ProjectStore store;
        try
        {
            store = ProjectStore.Open(launch.StorePath);
            if (launch.Seed) SeedData.FillIfEmpty(store);
        }
        catch (Exception error) when (error is CoreException or DllNotFoundException or InvalidOperationException)
        {
            Program.Log($"store failed: {error}");
            Ui.IsDark = Application.Current.RequestedTheme == ApplicationTheme.Dark;
            var failed = new Window { Title = "OpenBoard" };
            failed.Content = new Grid
            {
                Background = Ui.SolidBase,
                RequestedTheme = Ui.IsDark ? ElementTheme.Dark : ElementTheme.Light,
                Children =
                {
                    Ui.Unavailable("", "Your data could not be opened.", $"{error.Message}\n\n{launch.StorePath}"),
                },
            };
            failed.Activate();
            return;
        }
        var model = new AppModel(store, launch.StorePath, settings);
        window = new MainWindow(model, launch);
        window.Activate();
        Program.Log("window shown");
    }
}
