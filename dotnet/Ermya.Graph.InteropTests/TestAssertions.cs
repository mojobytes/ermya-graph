using Ermya.Graph;

internal static class TestAssertions
{
    internal static void Expect<T>(Action action) where T : Exception
    {
        try
        {
            action();
        }
        catch (T)
        {
            return;
        }
        throw new InvalidOperationException($"Expected {typeof(T).Name}.");
    }

    internal static ErmyaDiagnostic ExpectDiagnostic(ErmyaErrorKind kind, Action action)
    {
        try
        {
            action();
        }
        catch (ErmyaException error) when (error.Diagnostic?.Kind == kind)
        {
            return error.Diagnostic;
        }
        throw new InvalidOperationException($"Expected native diagnostic {kind}.");
    }
}
