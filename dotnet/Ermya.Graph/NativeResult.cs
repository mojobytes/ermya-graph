using System.Diagnostics.CodeAnalysis;
using System.Runtime.ExceptionServices;

namespace Ermya.Graph;

// A managed callback must report errors before returning across the C ABI.
internal sealed class NativeResult<T>
{
    private T value = default!;
    private bool captured;
    private ExceptionDispatchInfo? failure;

    internal uint Capture(Func<T> read)
    {
        try
        {
            value = read();
            captured = true;
            return 0;
        }
        catch (Exception exception)
        {
            failure = ExceptionDispatchInfo.Capture(exception);
            return 1;
        }
    }

    internal T Read(ErmyaErrorCode status)
    {
        return TryRead(status, out T? result)
            ? result
            : throw new ErmyaException("The embedded engine did not return a result.");
    }

    internal bool TryRead(ErmyaErrorCode status, [MaybeNullWhen(false)] out T result)
    {
        Check(status);
        result = value;
        return captured;
    }

    internal void Check(ErmyaErrorCode status)
    {
        ThrowIfFailed();
        NativeMethods.CheckStatus(status);
    }

    internal void ThrowIfFailed() => failure?.Throw();
}
