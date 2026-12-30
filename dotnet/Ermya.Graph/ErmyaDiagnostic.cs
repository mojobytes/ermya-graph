using System.Collections.ObjectModel;
using System.Runtime.InteropServices;

namespace Ermya.Graph;

public enum ErmyaErrorKind : ushort
{
    PrivateStorage = 1, SecondaryIndex, WriteConflict, NodeNotFound, EdgeNotFound, InvalidEntityUpdate,
    Io, CorruptPage, ChecksumMismatch, MissingPropertyBlob, BufferPoolExhausted, IncompatibleVersion,
    InvalidMagic, NotPersisted, DirtyStore, RecordTooLarge, InvalidStringRef, CorruptIndex, WalCorrupt,
    PatternVariableNotFound, InvalidPattern, GqlSyntaxError, GqlUnsupported, GqlCompileError,
    GqlMutationError, DeleteConnectedNode, QuotaExceeded, ConstraintViolation, InvalidCompositeKey,
    ConstraintActivationPending, Backup, MvccNotEnabled, TxnNotActive, TxnMemoryCapExceeded,
    AppendOnlyLabelInTxn, BatchLimitExceeded, MissingParameter, MissingPositionalParameter, UnsupportedParameterValue,
}

public enum BatchLimitKind { Operations, Bytes }

public abstract record ErmyaDiagnosticValue
{
    private ErmyaDiagnosticValue() { }

    public sealed record Text(string Value) : ErmyaDiagnosticValue;
    public sealed record Unsigned(ulong Value) : ErmyaDiagnosticValue;
    public sealed record Signed(long Value) : ErmyaDiagnosticValue;
    public sealed record BatchLimit(BatchLimitKind Value) : ErmyaDiagnosticValue;
}

public sealed record ErmyaDiagnostic(ErmyaErrorKind Kind, string Message,
    IReadOnlyDictionary<string, ErmyaDiagnosticValue> Fields);

internal static partial class NativeMethods
{
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint EngineErrorReceiver(ErmyaErrorKind kind, ByteView message);

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint EngineErrorFieldReceiver(ByteView name, byte tag, ulong number, ByteView text);

    [DllImport(Library, EntryPoint = "ermya_take_last_error", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode TakeLastError(ErmyaErrorCode status,
        EngineErrorReceiver error, EngineErrorFieldReceiver field);

    internal static ErmyaException ErrorFor(ErmyaErrorCode status, string? message = null, uint? line = null, uint? column = null)
    {
        var result = new NativeResult<ErmyaDiagnostic>();
        var fields = new Dictionary<string, ErmyaDiagnosticValue>(StringComparer.Ordinal);
        var fieldResult = new NativeResult<Dictionary<string, ErmyaDiagnosticValue>>();
        ErmyaErrorCode captured = TakeLastError(status, (kind, details) => result.Capture(() =>
            new ErmyaDiagnostic(kind, NativeUtf8.Decode(details), new ReadOnlyDictionary<string, ErmyaDiagnosticValue>(fields))),
            (name, tag, number, text) => fieldResult.Capture(() =>
            {
                ErmyaDiagnosticValue value = tag switch
                {
                    0 => new ErmyaDiagnosticValue.Text(NativeUtf8.Decode(text)),
                    1 => new ErmyaDiagnosticValue.Unsigned(number),
                    2 => new ErmyaDiagnosticValue.Signed(unchecked((long)number)),
                    3 when number <= 1 => new ErmyaDiagnosticValue.BatchLimit((BatchLimitKind)number),
                    _ => throw new InvalidOperationException("The graph returned an unknown diagnostic field type."),
                };
                fields.Add(NativeUtf8.Decode(name), value);
                return fields;
            }));
        result.ThrowIfFailed();
        fieldResult.ThrowIfFailed();
        ErmyaDiagnostic? diagnostic = captured == ErmyaErrorCode.Ok && result.TryRead(captured, out var value)
            ? value
            : null;
        return new ErmyaException(diagnostic?.Message ?? message ?? $"The embedded engine returned {status}.",
            status, line, column, diagnostic);
    }
}
