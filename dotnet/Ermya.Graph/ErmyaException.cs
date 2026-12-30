namespace Ermya.Graph;

/// <summary>A failure reported by the embedded graph engine.</summary>
public sealed class ErmyaException : Exception
{
    public ErmyaException(string message, ErmyaErrorCode code = ErmyaErrorCode.Unknown,
        uint? line = null, uint? column = null, ErmyaDiagnostic? diagnostic = null) : base(message)
    {
        Code = code;
        Line = line;
        Column = column;
        Diagnostic = diagnostic;
    }

    public ErmyaErrorCode Code { get; }
    public uint? Line { get; }
    public uint? Column { get; }
    public ErmyaDiagnostic? Diagnostic { get; }
}
