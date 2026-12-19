using System.Runtime.InteropServices;

namespace OpenBoard.Core;

internal static partial class Native
{
    private const string Library = "openboard_core";

    public const uint AbiVersion = 1;

    [LibraryImport(Library, EntryPoint = "ob_abi_version")]
    internal static partial uint ob_abi_version();

    [LibraryImport(Library, EntryPoint = "ob_store_open", StringMarshalling = StringMarshalling.Utf8)]
    private static partial IntPtr ob_store_open(string path, out IntPtr error);

    [LibraryImport(Library, EntryPoint = "ob_store_close")]
    private static partial void ob_store_close(IntPtr handle);

    [LibraryImport(Library, EntryPoint = "ob_store_call", StringMarshalling = StringMarshalling.Utf8)]
    private static partial IntPtr ob_store_call(StoreHandle handle, string method, string? arguments);

    [LibraryImport(Library, EntryPoint = "ob_string_free")]
    private static partial void ob_string_free(IntPtr value);

    [LibraryImport(Library, EntryPoint = "ob_default_store_path")]
    private static partial IntPtr ob_default_store_path();

    [LibraryImport(Library, EntryPoint = "ob_guide")]
    private static partial IntPtr ob_guide();

    internal sealed class StoreHandle : SafeHandle
    {
        public StoreHandle() : base(IntPtr.Zero, ownsHandle: true) { }

        public override bool IsInvalid => handle == IntPtr.Zero;

        protected override bool ReleaseHandle()
        {
            ob_store_close(handle);
            return true;
        }

        internal static StoreHandle Wrap(IntPtr raw)
        {
            var wrapped = new StoreHandle();
            wrapped.SetHandle(raw);
            return wrapped;
        }
    }

    public static void CheckVersion()
    {
        uint version;
        try
        {
            version = ob_abi_version();
        }
        catch (DllNotFoundException error)
        {
            throw new CoreException(CoreErrorKind.Storage, $"The OpenBoard core library is missing: {error.Message}");
        }
        if (version != AbiVersion)
        {
            throw new CoreException(CoreErrorKind.Storage,
                $"The OpenBoard core library is version {version}; this app needs version {AbiVersion}.");
        }
    }

    public static StoreHandle Open(string path)
    {
        CheckVersion();
        var raw = ob_store_open(path, out var error);
        if (raw == IntPtr.Zero)
        {
            throw new CoreException(CoreErrorKind.Storage, Take(error) ?? "The store could not be opened.");
        }
        return StoreHandle.Wrap(raw);
    }

    public delegate T SpanParser<out T>(ReadOnlySpan<byte> utf8);

    public static T Call<T>(StoreHandle handle, string method, string? arguments, SpanParser<T> parse)
    {
        if (handle.IsClosed || handle.IsInvalid)
        {
            throw new CoreException(CoreErrorKind.Storage, "The store is closed.");
        }
        var raw = ob_store_call(handle, method, arguments);
        if (raw == IntPtr.Zero)
        {
            throw new CoreException(CoreErrorKind.Storage, "The store gave no answer.");
        }
        try
        {
            unsafe
            {
                return parse(MemoryMarshal.CreateReadOnlySpanFromNullTerminated((byte*)raw));
            }
        }
        finally
        {
            ob_string_free(raw);
        }
    }

    public static string Call(StoreHandle handle, string method, string? arguments)
    {
        if (handle.IsClosed || handle.IsInvalid)
        {
            throw new CoreException(CoreErrorKind.Storage, "The store is closed.");
        }
        return Take(ob_store_call(handle, method, arguments)) ?? throw new CoreException(CoreErrorKind.Storage, "The store gave no answer.");
    }

    public static string DefaultStorePath() => Take(ob_default_store_path()) ?? "";

    public static string Guide() => Take(ob_guide()) ?? "";

    private static string? Take(IntPtr value)
    {
        if (value == IntPtr.Zero) return null;
        try
        {
            return Marshal.PtrToStringUTF8(value);
        }
        finally
        {
            ob_string_free(value);
        }
    }
}
