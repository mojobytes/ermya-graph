using System.Runtime.InteropServices;

namespace Ermya.Graph;

/// <summary>Configuration for a file-backed graph.</summary>
public sealed record GraphConfig
{
    private const int DefaultMemoryLimit = 64 * 1024 * 1024;

    public nuint MemoryLimitBytes { get; init; } = DefaultMemoryLimit;
    public bool CreateIfMissing { get; init; } = true;
    public nuint AdjCacheCapacity { get; init; } = 65_536;
    public bool WalEnabled { get; init; } = true;
    public ulong? WalCheckpointThresholdBytes { get; init; } = DefaultMemoryLimit;

    public static GraphConfig WithoutWal() => new() { WalEnabled = false };
}

[StructLayout(LayoutKind.Sequential)]
internal readonly struct GraphConfigView(GraphConfig config)
{
    internal readonly nuint MemoryLimitBytes = config.MemoryLimitBytes;
    internal readonly nuint AdjCacheCapacity = config.AdjCacheCapacity;
    internal readonly ulong WalCheckpointThresholdBytes = config.WalCheckpointThresholdBytes.GetValueOrDefault();
    internal readonly byte CreateIfMissing = config.CreateIfMissing ? (byte)1 : (byte)0;
    internal readonly byte WalEnabled = config.WalEnabled ? (byte)1 : (byte)0;
    internal readonly byte HasWalCheckpointThreshold = config.WalCheckpointThresholdBytes.HasValue ? (byte)1 : (byte)0;
}
