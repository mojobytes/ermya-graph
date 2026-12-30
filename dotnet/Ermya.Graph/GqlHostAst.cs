namespace Ermya.Graph;

public sealed class SecretPlainPassword(ReadOnlySpan<byte> bytes)
{
    private byte[]? value = bytes.ToArray();

    public byte[] CopyBytes() => (byte[])GetBytes().Clone();

    public byte[] IntoBytes() => Interlocked.Exchange(ref value, null)
        ?? throw new ObjectDisposedException(nameof(SecretPlainPassword));

    public override string ToString() => $"SecretPlainPassword(<{Volatile.Read(ref value)?.Length ?? 0} bytes>)";

    private byte[] GetBytes() => Volatile.Read(ref value) ?? throw new ObjectDisposedException(nameof(SecretPlainPassword));
}

public sealed record DatabaseOptions(ulong? MaxSizeBytes = null, nuint? MaxConnections = null);

public enum AccessLevelAst { Read, ReadWrite }

public abstract record GrantTargetAst
{
    private GrantTargetAst() { }

    public sealed record Named(string Name) : GrantTargetAst;
    public sealed record Wildcard : GrantTargetAst;
}

public abstract record AdminStatement
{
    private AdminStatement() { }

    public sealed record CreateUser(string Username, SecretPlainPassword Password) : AdminStatement;
    public sealed record DropUser(string Username) : AdminStatement;
    public sealed record AlterUserPassword(string Username, SecretPlainPassword Password) : AdminStatement;
    public sealed record AlterUserStatus(string Username, bool Enabled) : AdminStatement;
    public sealed record AlterUserAdmin(string Username, bool IsAdmin) : AdminStatement;
    public sealed record ShowUsers : AdminStatement;
    public sealed record CreateDatabase(string Name, bool IfNotExists, DatabaseOptions Options) : AdminStatement;
    public sealed record DropDatabase(string Name, bool IfExists) : AdminStatement;
    public sealed record ShowDatabases : AdminStatement;
    public sealed record Grant(string Username, GrantTargetAst Target, AccessLevelAst Level) : AdminStatement;
    public sealed record Revoke(string Username, GrantTargetAst Target) : AdminStatement;
    public sealed record ShowGrants(string? FilterUser) : AdminStatement;
}

public abstract record DdlStatement
{
    private DdlStatement() { }

    public sealed record CreateIndexLegacy(string Label, string Prop) : DdlStatement;
    public sealed record CreateIndexFor(string Label, string Prop) : DdlStatement;
    public sealed record DropIndex(string Label, string Prop) : DdlStatement;
    public sealed record CreateUniqueConstraint(string Label, string Prop) : DdlStatement;
    public sealed record DropConstraint(string Label, string Prop) : DdlStatement;
    public sealed record ShowIndexInfo : DdlStatement;
    public sealed record ShowConstraintInfo : DdlStatement;
    public sealed record SetLabelAppendOnly(string Label, bool On) : DdlStatement;
    public sealed record ShowAppendOnlyInfo : DdlStatement;
}
