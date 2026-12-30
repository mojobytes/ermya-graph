using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;

namespace Ermya.Graph;

/// <summary>A native capability for one extension's storage in one graph.</summary>
public sealed class PrivateNamespace : IDisposable
{
    internal PrivateNamespace(string name, PrivateNamespaceHandle handle)
    {
        Name = name;
        Handle = handle;
    }

    public string Name { get; }
    internal PrivateNamespaceHandle Handle { get; }

    public void Dispose() => Handle.Dispose();
}

internal sealed class PrivateNamespaceHandle : SafeHandleZeroOrMinusOneIsInvalid
{
    private PrivateNamespaceHandle() : base(ownsHandle: true) { }

    protected override bool ReleaseHandle()
    {
        NativeMethods.FreePrivateNamespace(handle);
        return true;
    }
}

internal static partial class NativeMethods
{
    [DllImport(Library, EntryPoint = "ermya_graph_register_private_namespace", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode RegisterPrivateNamespace(
        GraphHandle graph, byte[] name, nuint length, out PrivateNamespaceHandle handle);

    [DllImport(Library, EntryPoint = "ermya_private_namespace_free", CallingConvention = CallingConvention.Cdecl)]
    internal static extern void FreePrivateNamespace(nint handle);

    [DllImport(Library, EntryPoint = "ermya_graph_private_get", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode PrivateGet(
        GraphHandle graph, PrivateNamespaceHandle owner, byte[] key, nuint length, Utf8Receiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_private_get_in_transaction", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode PrivateGetInTransaction(
        GraphHandle graph, ulong txn, PrivateNamespaceHandle owner, byte[] key, nuint length, Utf8Receiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_private_put_in_transaction", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode PrivatePutInTransaction(
        GraphHandle graph, ulong txn, PrivateNamespaceHandle owner, byte[] key, nuint keyLength,
        byte[] value, nuint valueLength);

    [DllImport(Library, EntryPoint = "ermya_graph_private_delete_in_transaction", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode PrivateDeleteInTransaction(
        GraphHandle graph, ulong txn, PrivateNamespaceHandle owner, byte[] key, nuint length);
}

public sealed partial class Graph
{
    public PrivateNamespace RegisterPrivateNamespace(string name)
    {
        EnsureUsable();
        byte[] utf8 = NativeUtf8.Encode(name);
        ErmyaErrorCode status = NativeMethods.RegisterPrivateNamespace(
            handle, utf8, (nuint)utf8.Length, out PrivateNamespaceHandle owner);
        if (status != ErmyaErrorCode.Ok)
        {
            owner.Dispose();
            NativeMethods.CheckStatus(status);
        }
        return new PrivateNamespace(name, owner);
    }

    public byte[]? PrivateGet(PrivateNamespace owner, byte[] key) =>
        ReadPrivate(owner, key, (capability, bytes, receive) =>
            NativeMethods.PrivateGet(handle, capability, bytes, (nuint)bytes.Length, receive));

    public byte[]? PrivateGetInTransaction(ulong txn, PrivateNamespace owner, byte[] key) =>
        ReadPrivate(owner, key, (capability, bytes, receive) =>
            NativeMethods.PrivateGetInTransaction(handle, txn, capability, bytes, (nuint)bytes.Length, receive));

    public void PrivatePutInTransaction(ulong txn, PrivateNamespace owner, byte[] key, byte[] value)
    {
        EnsureUsable();
        ArgumentNullException.ThrowIfNull(owner);
        ArgumentNullException.ThrowIfNull(key);
        ArgumentNullException.ThrowIfNull(value);
        NativeMethods.CheckStatus(NativeMethods.PrivatePutInTransaction(
            handle, txn, owner.Handle, key, (nuint)key.Length, value, (nuint)value.Length));
    }

    public void PrivateDeleteInTransaction(ulong txn, PrivateNamespace owner, byte[] key)
    {
        EnsureUsable();
        ArgumentNullException.ThrowIfNull(owner);
        ArgumentNullException.ThrowIfNull(key);
        NativeMethods.CheckStatus(NativeMethods.PrivateDeleteInTransaction(
            handle, txn, owner.Handle, key, (nuint)key.Length));
    }

    private byte[]? ReadPrivate(
        PrivateNamespace owner, byte[] key,
        Func<PrivateNamespaceHandle, byte[], NativeMethods.Utf8Receiver, ErmyaErrorCode> read)
    {
        EnsureUsable();
        ArgumentNullException.ThrowIfNull(owner);
        ArgumentNullException.ThrowIfNull(key);
        byte[]? value = null;
        var result = new NativeResult<byte[]>();
        ErmyaErrorCode status = read(owner.Handle, key,
            (bytes, length) => result.Capture(() => value = new ByteView(bytes, length).Copy()));
        result.Check(status);
        return value;
    }
}
