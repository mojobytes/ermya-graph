using System.Runtime.InteropServices;

namespace Ermya.Graph;

/// <summary>A mutable view restricted to the thread and lifetime of a schema callback.</summary>
public sealed class SchemaCatalogEditor
{
    private readonly Thread thread = Thread.CurrentThread;
    private nint catalog;

    internal SchemaCatalogEditor(nint catalog) => this.catalog = catalog;

    internal void Expire() => catalog = 0;

    public SchemaCatalog Snapshot()
    {
        EnsureUsable();
        return Graph.ReadSchemaCatalog(receive => NativeMethods.SchemaEditorSnapshot(catalog, receive));
    }

    public void AddIndex(string label, string property) => Change(SchemaEdit.AddIndex, label, property);
    public void RemoveIndex(string label, string property) => Change(SchemaEdit.RemoveIndex, label, property);
    public void AddUniqueConstraint(string label, string property) => Change(SchemaEdit.AddConstraint, label, property);
    public void RemoveUniqueConstraint(string label, string property) => Change(SchemaEdit.RemoveConstraint, label, property);

    /// <summary>Edits the catalog declaration. Use Graph.SetLabelAppendOnly to update the graph's live fast path.</summary>
    public void MarkLabelAppendOnly(string label, ulong sinceNodeId) =>
        Change(SchemaEdit.MarkAppendOnly, label, since: sinceNodeId);

    public void UnmarkLabelAppendOnly(string label) => Change(SchemaEdit.UnmarkAppendOnly, label);

    private void Change(SchemaEdit operation, string label, string? property = null, ulong since = 0)
    {
        EnsureUsable();
        if (operation is SchemaEdit.AddIndex or SchemaEdit.RemoveIndex or SchemaEdit.AddConstraint or SchemaEdit.RemoveConstraint)
            ArgumentNullException.ThrowIfNull(property);
        using var inputs = new PinnedInputs();
        NativeMethods.CheckStatus(NativeMethods.SchemaEditorChange(catalog, operation,
            inputs.Pin(NativeUtf8.Encode(label)), property is null ? default : inputs.Pin(NativeUtf8.Encode(property)), since));
    }

    private void EnsureUsable()
    {
        ObjectDisposedException.ThrowIf(catalog == 0, this);
        if (Thread.CurrentThread != thread)
            throw new InvalidOperationException("The schema view is confined to the callback thread.");
    }
}

public sealed partial class Graph
{
    /// <summary>Edits the native catalog under an exclusive callback. PersistSchema or Flush persists changes.</summary>
    /// <remarks>Each edit applies immediately. An exception from the callback leaves completed edits in the catalog.</remarks>
    public T SchemaCatalogMut<T>(Func<SchemaCatalogEditor, T> edit)
    {
        ArgumentNullException.ThrowIfNull(edit);
        EnsureUsable();
        var result = new NativeResult<T>();
        ErmyaErrorCode status = NativeMethods.EditSchemaCatalog(handle, borrowed => result.Capture(() =>
            callbackGuard.Invoke(() =>
            {
                var editor = new SchemaCatalogEditor(borrowed);
                try
                {
                    return edit(editor);
                }
                finally
                {
                    editor.Expire();
                }
            })));
        return result.Read(status);
    }

    public void SchemaCatalogMut(Action<SchemaCatalogEditor> edit)
    {
        ArgumentNullException.ThrowIfNull(edit);
        SchemaCatalogMut(editor =>
        {
            edit(editor);
            return true;
        });
    }
}

internal enum SchemaEdit : byte
{
    AddIndex, RemoveIndex, AddConstraint, RemoveConstraint, MarkAppendOnly, UnmarkAppendOnly,
}

internal static partial class NativeMethods
{
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint SchemaEditorReceiver(nint catalog);

    [DllImport(Library, EntryPoint = "ermya_graph_edit_schema", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode EditSchemaCatalog(GraphHandle graph, SchemaEditorReceiver edit);

    [DllImport(Library, EntryPoint = "ermya_schema_editor_snapshot", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode SchemaEditorSnapshot(nint catalog, SchemaReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_schema_editor_change", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode SchemaEditorChange(nint catalog, SchemaEdit operation,
        ByteView label, ByteView property, ulong since);
}
