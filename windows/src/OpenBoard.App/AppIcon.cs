using System.Runtime.InteropServices;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using OpenBoard.Core;
using Windows.Foundation;
using WinRT.Interop;

namespace OpenBoard.App;

public static partial class AppIcon
{
    private sealed class WindowIconState
    {
        public nint Small;
        public nint Big;
        public uint Dpi;
        public string? File;
        public Action? Unsubscribe;
    }

    private static readonly Dictionary<Window, WindowIconState> AppliedIcons = new();

    private static (AppIconStyle, AppIconLook) Choice(AppSettings settings) =>
        (settings.Choice(SettingKey.AppIcon, AppIconStyle.Columns), settings.Choice(SettingKey.AppIconLook, AppIconLook.Light));

    public static string IconFile(AppSettings settings)
    {
        var (style, look) = Choice(settings);
        var folder = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "OpenBoard", "Icons");
        return AppIconArt.EnsureIconFile(folder, style, look);
    }

    public static void Apply(Window window, AppSettings settings, bool refreshShortcuts = false)
    {
        try
        {
            var file = IconFile(settings);
            window.AppWindow.SetIcon(file);
            var state = EnsureState(window);
            state.File = file;
            ApplyWindowIcons(window, state, file);
            if (refreshShortcuts) ShortcutIcons.Refresh(file);
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or COMException)
        {
        }
    }

    public static void Clear(Window window)
    {
        if (!AppliedIcons.Remove(window, out var state)) return;
        state.Unsubscribe?.Invoke();
        state.Unsubscribe = null;
        DestroyPair(state);
    }

    public static ImageSource Source(AppSettings settings, int size = 32)
    {
        var (style, look) = Choice(settings);
        return Bitmap(style, look, size);
    }

    public static ImageSource Bitmap(AppIconStyle style, AppIconLook look, int size)
    {
        var png = AppIconArt.Png(AppIconArt.Render(style, look, size), size);
        var bitmap = new BitmapImage();
        using var stream = new Windows.Storage.Streams.InMemoryRandomAccessStream();
        using (var writer = new Windows.Storage.Streams.DataWriter(stream.GetOutputStreamAt(0)))
        {
            writer.WriteBytes(png);
            writer.StoreAsync().AsTask().GetAwaiter().GetResult();
        }
        stream.Seek(0);
        bitmap.SetSource(stream);
        return bitmap;
    }

    private const uint WmSetIcon = 0x0080;
    private const nint IconSmall = 0;
    private const nint IconBig = 1;
    private const uint ImageIcon = 1;
    private const uint LrLoadFromFile = 0x0010;
    private const int SmCxIcon = 11;
    private const int SmCyIcon = 12;
    private const int SmCxSmIcon = 49;
    private const int SmCySmIcon = 50;

    private static WindowIconState EnsureState(Window window)
    {
        if (AppliedIcons.TryGetValue(window, out var existing)) return existing;
        var state = new WindowIconState();
        var appWindow = window.AppWindow;
        TypedEventHandler<object, WindowEventArgs>? onClosed = null;
        TypedEventHandler<AppWindow, AppWindowChangedEventArgs>? onChanged = null;
        onClosed = (_, _) => Clear(window);
        onChanged = (_, e) =>
        {
            if ((!e.DidPositionChange && !e.DidSizeChange) || state.File is not { } file) return;
            var hwnd = WindowNative.GetWindowHandle(window);
            if (hwnd == nint.Zero) return;
            if (CurrentDpi(hwnd) == state.Dpi) return;
            try
            {
                ApplyWindowIcons(window, state, file);
            }
            catch (Exception error) when (error is IOException or UnauthorizedAccessException or COMException)
            {
            }
        };
        window.Closed += onClosed;
        appWindow.Changed += onChanged;
        state.Unsubscribe = () =>
        {
            window.Closed -= onClosed;
            try { appWindow.Changed -= onChanged; }
            catch (COMException) { }
        };
        AppliedIcons[window] = state;
        return state;
    }

    private static uint CurrentDpi(nint hwnd)
    {
        var dpi = GetDpiForWindow(hwnd);
        return dpi == 0 ? 96 : dpi;
    }

    private static void ApplyWindowIcons(Window window, WindowIconState state, string file)
    {
        var hwnd = WindowNative.GetWindowHandle(window);
        if (hwnd == nint.Zero) return;

        // Keep the default AppUserModelID so existing pinned and Start Menu shortcuts keep matching
        // the running window; WM_SETICON updates the title bar, Alt+Tab, and unpinned taskbar button.
        var dpi = CurrentDpi(hwnd);
        var small = LoadImage(nint.Zero, file, ImageIcon, GetSystemMetricsForDpi(SmCxSmIcon, dpi), GetSystemMetricsForDpi(SmCySmIcon, dpi), LrLoadFromFile);
        var big = LoadImage(nint.Zero, file, ImageIcon, GetSystemMetricsForDpi(SmCxIcon, dpi), GetSystemMetricsForDpi(SmCyIcon, dpi), LrLoadFromFile);
        if (small == nint.Zero && big == nint.Zero) return;

        if (small != nint.Zero)
        {
            SendMessage(hwnd, WmSetIcon, IconSmall, small);
            if (state.Small != nint.Zero) DestroyIcon(state.Small);
            state.Small = small;
        }
        if (big != nint.Zero)
        {
            SendMessage(hwnd, WmSetIcon, IconBig, big);
            if (state.Big != nint.Zero) DestroyIcon(state.Big);
            state.Big = big;
        }
        state.Dpi = dpi;
    }

    private static void DestroyPair(WindowIconState state)
    {
        if (state.Small != nint.Zero)
        {
            DestroyIcon(state.Small);
            state.Small = nint.Zero;
        }
        if (state.Big != nint.Zero)
        {
            DestroyIcon(state.Big);
            state.Big = nint.Zero;
        }
    }

    [LibraryImport("user32.dll", EntryPoint = "LoadImageW", StringMarshalling = StringMarshalling.Utf16)]
    private static partial nint LoadImage(nint hInst, string name, uint type, int cx, int cy, uint fuLoad);

    [LibraryImport("user32.dll", EntryPoint = "SendMessageW")]
    private static partial nint SendMessage(nint hwnd, uint msg, nint wParam, nint lParam);

    [LibraryImport("user32.dll")]
    private static partial uint GetDpiForWindow(nint hwnd);

    [LibraryImport("user32.dll")]
    private static partial int GetSystemMetricsForDpi(int index, uint dpi);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool DestroyIcon(nint hIcon);
}
