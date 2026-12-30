using System.Runtime.InteropServices;

namespace Ermya.Graph;

internal sealed class PersistentCallbacks
{
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate void Release(nint context);

    private static readonly Release Drop = ReleaseContext;
    internal static readonly nint ReleasePointer = Marshal.GetFunctionPointerForDelegate(Drop);

    private sealed record Registration(PersistentCallbacks Owner, object State, Action? OnRelease);

    private readonly HashSet<Registration> registrations = new(ReferenceEqualityComparer.Instance);

    internal nint Register(object state, Action? onRelease = null)
    {
        var entry = new Registration(this, state, onRelease);
        // Keep the cookie usable through SafeHandle finalization, while the
        // operating handle owns the only strong lifetime anchor for callbacks.
        GCHandle cookie = GCHandle.Alloc(entry, GCHandleType.WeakTrackResurrection);
        try
        {
            lock (registrations)
                registrations.Add(entry);
            return GCHandle.ToIntPtr(cookie);
        }
        catch
        {
            cookie.Free();
            throw;
        }
    }

    internal static T State<T>(nint context) where T : class =>
        ((Registration)GCHandle.FromIntPtr(context).Target!).State as T
            ?? throw new InvalidOperationException("The graph callback registration has expired.");

    internal static void ReleaseContext(nint context)
    {
        GCHandle cookie = GCHandle.FromIntPtr(context);
        try
        {
            if (cookie.Target is Registration entry)
            {
                lock (entry.Owner.registrations)
                    entry.Owner.registrations.Remove(entry);
                entry.OnRelease?.Invoke();
            }
        }
        finally
        {
            cookie.Free();
        }
    }
}
