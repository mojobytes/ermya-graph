namespace Ermya.Graph;

internal sealed class GraphCallbackGuard
{
    private sealed class Invocation
    {
        internal volatile bool Active = true;
    }

    private readonly AsyncLocal<Invocation?> current = new();

    internal void EnsureOutsideCallback()
    {
        if (current.Value is { Active: true })
            throw new InvalidOperationException("A native callback cannot access its own graph.");
    }

    internal T Invoke<T>(Func<T> callback)
    {
        EnsureOutsideCallback();
        var invocation = new Invocation();
        current.Value = invocation;
        try
        {
            return callback();
        }
        finally
        {
            invocation.Active = false;
            current.Value = null;
        }
    }
}
