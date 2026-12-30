using Ermya.Graph;

internal static class WalTests
{
    internal static void Run()
    {
        string path = Path.Combine(AppContext.BaseDirectory, $"wal-{Guid.NewGuid():N}.log");
        byte[] slot = new byte[128];
        byte[] page = new byte[4096];
        slot[127] = 51;
        page[4095] = 77;
        try
        {
            using (var writer = WalWriter.Open(path))
            {
                if (writer.NextLsn != 1 || writer.BytesWritten != 0)
                    throw new InvalidOperationException("The new WAL writer inherited state.");
                WalRecord[] records =
                [
                    new WalRecord.Begin(999, 70), new WalRecord.WriteNode(999, 300, 12, slot, 70),
                    new WalRecord.WriteEdge(999, 301, 13, slot, null),
                    new WalRecord.WriteAdjPage(999, 302, page, 70), new WalRecord.WriteStringPage(999, 303, page, null),
                    new WalRecord.WriteOverflowPage(999, 304, page, 70),
                    new WalRecord.TombstoneNode(999, ulong.MaxValue, 70),
                    new WalRecord.TombstoneEdge(999, 900, null),
                    new WalRecord.PrivateWrite(999, "domain", new byte[] { 66, 0 }, new byte[] { 8, 255 }, 70),
                    new WalRecord.PrivateWrite(999, "domain", new byte[] { 66, 0 }, null, 70),
                    new WalRecord.FreeListState(999, 2, 45, 98, 3), new WalRecord.Commit(999, 70),
                    new WalRecord.Rollback(999, 71), new WalRecord.Checkpoint(999),
                ];
                for (int i = 0; i < records.Length; i++)
                {
                    if (writer.Append(records[i]) != (ulong)i + 1)
                        throw new InvalidOperationException("The native WAL did not assign sequential LSNs.");
                }
                writer.Sync();
                if (writer.BytesWritten == 0 || writer.NextLsn != 15)
                    throw new InvalidOperationException("The WAL writer did not update its counters.");
            }

            using (var corruptTail = new FileStream(path, FileMode.Append, FileAccess.Write))
                corruptTail.Write(new byte[] { 42, 42, 42 });
            using (var reader = WalReader.Open(path))
            using (WalRecordIter iterator = reader.Records())
            {
                var values = new List<WalRecord>();
                if (iterator.SkippedCount != 0)
                    throw new InvalidOperationException("A fresh WAL iterator had skipped data.");
                while (iterator.MoveNext())
                    values.Add(iterator.Current);
                if (iterator.SkippedCount != 1 || values.Count != 14
                    || values[0] is not WalRecord.Begin(1, 70)
                    || values[1] is not WalRecord.WriteNode(2, 300, 12, var readSlot, 70) || readSlot.Span[127] != 51
                    || values[2] is not WalRecord.WriteEdge(3, 301, 13, _, null)
                    || values[3] is not WalRecord.WriteAdjPage(4, 302, var readPage, 70) || readPage.Span[4095] != 77
                    || values[4] is not WalRecord.WriteStringPage(5, 303, _, null)
                    || values[5] is not WalRecord.WriteOverflowPage(6, 304, _, 70)
                    || values[6] is not WalRecord.TombstoneNode(7, ulong.MaxValue, 70)
                    || values[7] is not WalRecord.TombstoneEdge(8, 900, null)
                    || values[8] is not WalRecord.PrivateWrite(9, "domain", var key, var payload, 70)
                    || !key.Span.SequenceEqual(new byte[] { 66, 0 }) || payload?.Span[1] != 255
                    || values[9] is not WalRecord.PrivateWrite(10, "domain", _, null, 70)
                    || values[10] is not WalRecord.FreeListState(11, 2, 45, 98, 3)
                    || values[11] is not WalRecord.Commit(12, 70) || values[12] is not WalRecord.Rollback(13, 71)
                    || values[13] is not WalRecord.Checkpoint(14))
                    throw new InvalidOperationException("Typed WAL records lost their payload or recovery statistics.");
            }
            WalReadResult summary = WalReader.ReadAll(path);
            if (summary.Records.Count != 14 || summary.SkippedCorruptRegions != 1
                || !summary.CommittedTxnIds.SetEquals([70]))
                throw new InvalidOperationException("The native aggregate WAL read lost commit or corruption information.");
            using (var writer = WalWriter.Open(path))
            {
                if (writer.NextLsn != 15)
                    throw new InvalidOperationException("Reopening the WAL did not recover its next LSN.");
                writer.Truncate();
                if (writer.BytesWritten != 0 || writer.Append(new WalRecord.Checkpoint(0)) != 15)
                    throw new InvalidOperationException("Truncation reset the LSN of an open writer.");
                writer.Sync();
            }
            if (WalReader.ReadAll(path).Records.Single().Lsn != 15)
                throw new InvalidOperationException("The WAL retained records after truncation.");
        }
        finally
        {
            File.Delete(path);
        }
    }
}
