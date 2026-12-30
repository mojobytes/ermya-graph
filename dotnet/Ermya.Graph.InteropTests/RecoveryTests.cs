using Ermya.Graph;

internal static class RecoveryTests
{
    internal static void Run()
    {
        string root = Path.Combine(AppContext.BaseDirectory, $"recovery-{Guid.NewGuid():N}");
        Directory.CreateDirectory(root);
        try
        {
            string live = Backup.ValidatePathUnder("live", root);
            string snapshot = Backup.ValidatePathUnder("snapshot", root);
            Backup.ValidateDbName("data_01");
            Reject(() => Backup.ValidateDbName("system"), ErmyaErrorCode.BackupError);
            Reject(() => Backup.ValidatePathUnder("../other", root), ErmyaErrorCode.BackupError);
            if (OperatingSystem.IsLinux() || OperatingSystem.IsMacOS())
            {
                string data = Directory.CreateDirectory(Path.Combine(root, "data")).FullName;
                string other = Directory.CreateDirectory(Path.Combine(root, "alternate")).FullName;
                Directory.CreateSymbolicLink(Path.Combine(data, "link"), other);
                Reject(() => Backup.ValidatePathUnder(Path.Combine("link", "child"), data), ErmyaErrorCode.BackupError);
            }
            using (var graph = Graph.Open(live))
            {
                graph.AddNode("Before");
                graph.Flush();
            }
            Backup.CopyDbFilesAtomic(live, snapshot);
            string blocked = Path.Combine(root, "blocked");
            File.WriteAllText(blocked, "fixture");
            Reject(() => Backup.RestoreDbFilesAtomic(snapshot, Path.Combine(blocked, "live")),
                ErmyaErrorCode.RestoreCopyFailed, ErmyaErrorKind.Io);
            using (var graph = Graph.Open(live))
            {
                graph.AddNode("After");
                graph.Flush();
            }
            Backup.RestoreDbFilesAtomic(snapshot, live);
            Reject(() => Backup.RestoreDbFilesAtomic(Path.Combine(root, "missing"), live),
                ErmyaErrorCode.RestoreSourceInvalid);
            using (var graph = Graph.Open(live))
            {
                if (graph.NodeCount != 1 || graph.NodesByLabel("Before").Count != 1)
                    throw new InvalidOperationException("The restored graph differed from the flushed snapshot.");
            }
            string corrupt = Path.Combine(root, "corrupt");
            Backup.CopyDbFilesAtomic(snapshot, corrupt);
            using (var data = File.OpenWrite(Path.Combine(corrupt, "nodes.db")))
                data.Write(new byte[64]);
            var corruptPage = TestAssertions.ExpectDiagnostic(ErmyaErrorKind.CorruptPage, () => Graph.Open(corrupt));
            if (corruptPage.Fields["file"] is not ErmyaDiagnosticValue.Text("nodes.db")
                || corruptPage.Fields["page_id"] is not ErmyaDiagnosticValue.Unsigned(0)
                || corruptPage.Fields["reason"] is not ErmyaDiagnosticValue.Text { Value.Length: > 0 })
                throw new InvalidOperationException("The graph lost the corrupt page details.");
            Reject(() => Backup.RestoreDbFilesAtomic(corrupt, live), ErmyaErrorCode.RestoreValidationFailed);
            using (var graph = Graph.Open(live))
            {
                if (graph.NodeCount != 1 || graph.NodesByLabel("Before").Count != 1)
                    throw new InvalidOperationException("Failed restore did not reinstate the original graph.");
            }
            if (Backup.ReconcileRestoreArtifacts(live) != ReconcileOutcome.Clean)
                throw new InvalidOperationException("A healthy database unexpectedly needed reconciliation.");

            Directory.Move(live, live + ".bak");
            if (Backup.ReconcileRestoreArtifacts(live) != ReconcileOutcome.RolledBackFromBackup)
                throw new InvalidOperationException("The native restore reconciler did not recover the backup.");
            Backup.CopyDbFilesAtomic(snapshot, live + ".bak");
            if (Backup.ReconcileRestoreArtifacts(live) != ReconcileOutcome.RemovedResidual
                || Directory.Exists(live + ".bak"))
                throw new InvalidOperationException("The native restore reconciler left residual backup artifacts.");

            VerifyMetaDiagnostics(snapshot);
        }
        finally
        {
            Directory.Delete(root, recursive: true);
        }
    }

    private static void VerifyMetaDiagnostics(string path)
    {
        string meta = Path.Combine(path, "graph.meta");
        byte[] source = File.ReadAllBytes(meta);
        byte[] bad = (byte[])source.Clone();
        bad[0] ^= 0xff;
        File.WriteAllBytes(meta, bad);
        TestAssertions.ExpectDiagnostic(ErmyaErrorKind.InvalidMagic, () => Graph.Open(path));

        source.CopyTo(bad, 0);
        bad[4] = 0xfe;
        bad[5] = 0xff;
        File.WriteAllBytes(meta, bad);
        var version = TestAssertions.ExpectDiagnostic(ErmyaErrorKind.IncompatibleVersion, () => Graph.Open(path));
        if (version.Fields["found"] is not ErmyaDiagnosticValue.Unsigned(0xfffe)
            || version.Fields["expected"] is not ErmyaDiagnosticValue.Unsigned(var expected)
            || expected != System.Buffers.Binary.BinaryPrimitives.ReadUInt16LittleEndian(source.AsSpan(4, 2)))
            throw new InvalidOperationException("The graph lost the incompatible format versions.");

        source.CopyTo(bad, 0);
        bad[8] ^= 1;
        File.WriteAllBytes(meta, bad);
        var checksum = TestAssertions.ExpectDiagnostic(ErmyaErrorKind.ChecksumMismatch, () => Graph.Open(path));
        if (checksum.Fields["file"] is not ErmyaDiagnosticValue.Text("graph.meta")
            || checksum.Fields["page_id"] is not ErmyaDiagnosticValue.Unsigned(0)
            || checksum.Fields["actual"] is not ErmyaDiagnosticValue.Unsigned(var actual)
            || checksum.Fields["expected"] is not ErmyaDiagnosticValue.Unsigned(var stored)
            || (actual ^ stored) != 1)
            throw new InvalidOperationException("The graph lost the metadata checksum or page details.");
    }

    private static void Reject(Action action, ErmyaErrorCode code, ErmyaErrorKind? kind = null)
    {
        try
        {
            action();
        }
        catch (ErmyaException exception) when (exception.Code == code && (kind is null || exception.Diagnostic?.Kind == kind))
        {
            return;
        }
        throw new InvalidOperationException($"Expected native recovery error {code}.");
    }
}
