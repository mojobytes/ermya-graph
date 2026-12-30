using Ermya.Graph;
using System.Reflection;

internal static class ApiInventoryTests
{
    internal static void Verify(string path)
    {
        Type[] types = typeof(Graph).Assembly.GetExportedTypes();
        var missing = new List<string>();
        int verified = 0;
        foreach (string line in File.ReadLines(path).Skip(1))
        {
            string[] row = line.Split('\t');
            if (row[3] != "verified")
                continue;
            verified++;
            if (!MemberExists(types, row[4]))
                missing.Add($"{row[0]} -> {row[4]}");
        }
        if (missing.Count != 0)
            throw new InvalidOperationException("Verified inventory members absent from the managed assembly.\n"
                + string.Join('\n', missing));
        VerifyDiagnosticDiscriminants();
        Console.WriteLine($"Resolved {verified} verified C# inventory mappings in the public assembly.");
    }

    private static void VerifyDiagnosticDiscriminants()
    {
        // These faults are injected only in the Rust ABI tests. Keep the
        // assembly's discriminants aligned with those tested wire values.
        if ((ushort)ErmyaErrorKind.MissingPropertyBlob != 10
            || (ushort)ErmyaErrorKind.BufferPoolExhausted != 11
            || (ushort)ErmyaErrorKind.DirtyStore != 15
            || (ushort)ErmyaErrorKind.InvalidStringRef != 17
            || (ushort)ErmyaErrorKind.WalCorrupt != 19
            || (uint)ErmyaErrorCode.RestoreRollbackFailed != 27)
            throw new InvalidOperationException("A managed diagnostic discriminant differs from the native ABI.");
    }

    private static bool MemberExists(Type[] types, string target)
    {
        if (target.StartsWith("IReadOnlyList<", StringComparison.Ordinal) && target.EndsWith('>'))
            return MemberExists(types, target[14..^1]);
        if (target.StartsWith("IReadOnlyDictionary<string, ", StringComparison.Ordinal) && target.EndsWith('>'))
            return MemberExists(types, target[28..^1]);
        if (target.StartsWith("new ", StringComparison.Ordinal) && target.EndsWith("()", StringComparison.Ordinal))
            target = target[4..^2] + ".New";

        string[] names = target.Split('.');
        Type? type = types.FirstOrDefault(candidate => !candidate.IsNested && candidate.Name == names[0]);
        if (type is null)
            return false;
        for (int index = 1; index < names.Length; index++)
        {
            string name = names[index];
            Type? nested = type.GetNestedType(name, BindingFlags.Public);
            if (nested is not null)
            {
                type = nested;
                continue;
            }
            if (index != names.Length - 1)
                return false;
            if (name == "New" && type.GetConstructors().Length != 0)
                return true;
            return type.GetMember(name, BindingFlags.Public | BindingFlags.Instance | BindingFlags.Static).Length != 0;
        }
        return true;
    }
}
