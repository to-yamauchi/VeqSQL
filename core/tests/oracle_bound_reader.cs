// Test-only Oracle ODBC bound-column reader. The caller owns the connection.
// This class owns the statement, including all bound buffers, until disposal.
public sealed class SafeSqlBoundReader : System.IDisposable {
    [System.Runtime.InteropServices.DllImport("odbc32.dll")] static extern short SQLAllocHandle(short type, System.IntPtr input, out System.IntPtr output);
    [System.Runtime.InteropServices.DllImport("odbc32.dll")] static extern short SQLFreeHandle(short type, System.IntPtr handle);
    [System.Runtime.InteropServices.DllImport("odbc32.dll", CharSet=System.Runtime.InteropServices.CharSet.Unicode, EntryPoint="SQLExecDirectW")] static extern short SQLExecDirect(System.IntPtr statement, string sql, int length);
    [System.Runtime.InteropServices.DllImport("odbc32.dll")] static extern short SQLNumResultCols(System.IntPtr statement, out short count);
    [System.Runtime.InteropServices.DllImport("odbc32.dll", CharSet=System.Runtime.InteropServices.CharSet.Unicode, EntryPoint="SQLDescribeColW")] static extern short SQLDescribeCol(System.IntPtr statement, ushort col, System.Text.StringBuilder name, short capacity, out short nameLength, out short type, out System.UIntPtr size, out short scale, out short nullable);
    [System.Runtime.InteropServices.DllImport("odbc32.dll", CharSet=System.Runtime.InteropServices.CharSet.Unicode, EntryPoint="SQLColAttributeW")] static extern short SQLColAttribute(System.IntPtr statement, ushort col, ushort field, System.Text.StringBuilder text, short capacityBytes, out short lengthBytes, out System.IntPtr numeric);
    [System.Runtime.InteropServices.DllImport("odbc32.dll")] static extern short SQLBindCol(System.IntPtr statement, ushort col, short type, System.IntPtr data, System.IntPtr capacity, System.IntPtr indicator);
    [System.Runtime.InteropServices.DllImport("odbc32.dll")] static extern short SQLFetch(System.IntPtr statement);
    static void Check(short status) { if (status != 0 && status != 1) throw new System.InvalidOperationException("ODBC operation failed"); }
    readonly System.Collections.Generic.List<System.IntPtr> buffers = new System.Collections.Generic.List<System.IntPtr>();
    readonly System.Collections.Generic.List<System.IntPtr> indicators = new System.Collections.Generic.List<System.IntPtr>();
    readonly System.Collections.Generic.List<int> capacities = new System.Collections.Generic.List<int>();
    readonly System.Collections.Generic.List<bool> diagnosticLongText = new System.Collections.Generic.List<bool>();
    System.IntPtr statement;
    bool disposed;
    public readonly System.Collections.Generic.List<string> Columns = new System.Collections.Generic.List<string>();
    public readonly System.Collections.Generic.List<short> Types = new System.Collections.Generic.List<short>();
    const int MaxColumns = 256;
    const int MaxRows = 10000;
    const int MaxBytes = 16 * 1024 * 1024;
    const int MaxCellCharacters = 100000;
    const int MaxCellUnits = MaxCellCharacters * 2 + 2;
    const int MaxBindBytes = 8 * 1024 * 1024;

    public SafeSqlBoundReader(System.IntPtr connection, string sql) : this(connection, sql, false) { }
    // The override is for isolated diagnostic comparison only, never product use.
    public SafeSqlBoundReader(System.IntPtr connection, string sql, bool allowUnverifiedLongText) {
        try {
            Check(SQLAllocHandle(3, connection, out statement));
            Check(SQLExecDirect(statement, sql, -3));
            short count; Check(SQLNumResultCols(statement, out count));
            if (count < 1 || count > MaxColumns) throw new System.InvalidOperationException("column limit");
            long bindBytes=0;
            for (ushort col=1; col<=count; col++) {
                var name=new System.Text.StringBuilder(1024); short length, type, scale, nullable; System.UIntPtr size;
                short status=SQLDescribeCol(statement, col, name, (short)name.Capacity, out length, out type, out size, out scale, out nullable);
                Check(status);
                if (length < 0 || length >= name.Capacity) throw new System.InvalidOperationException("column name limit");
                if (type == -2 || type == -3 || type == -4) throw new System.InvalidOperationException("binary column unsupported");
                var nativeName=new System.Text.StringBuilder(128); short nativeLength; System.IntPtr unused;
                Check(SQLColAttribute(statement, col, 14, nativeName, checked((short)(nativeName.Capacity * 2)), out nativeLength, out unused));
                if (nativeLength < 0 || nativeLength >= nativeName.Capacity * 2 || (nativeLength & 1) != 0) throw new System.InvalidOperationException("type name unavailable");
                if ((type == -1 || nativeName.ToString().Equals("CLOB", System.StringComparison.OrdinalIgnoreCase)) && !allowUnverifiedLongText) throw new System.InvalidOperationException("long text Unicode safety unverified");
                diagnosticLongText.Add(allowUnverifiedLongText && (type == -1 || nativeName.ToString().Equals("CLOB", System.StringComparison.OrdinalIgnoreCase)));
                Columns.Add(name.ToString()); Types.Add(type);
                ulong declared=size.ToUInt64();
                ulong units = (type == -1 || type == -10 || declared == 0) ? (ulong)MaxCellUnits : System.Math.Min((ulong)MaxCellUnits, System.Math.Max(64UL, declared > (ulong)MaxCellUnits / 2 ? (ulong)MaxCellUnits : declared * 2));
                int capacity=checked(((int)units + 1) * 2);
                bindBytes += capacity + System.IntPtr.Size;
                if (bindBytes > MaxBindBytes) throw new System.InvalidOperationException("bind memory limit");
                System.IntPtr data=System.Runtime.InteropServices.Marshal.AllocHGlobal(capacity);
                buffers.Add(data);
                capacities.Add(capacity);
                System.IntPtr indicator=System.Runtime.InteropServices.Marshal.AllocHGlobal(System.IntPtr.Size);
                indicators.Add(indicator);
                Check(SQLBindCol(statement, col, -8, data, new System.IntPtr(capacity), indicator));
            }
        } catch { Dispose(); throw; }
    }
    public System.Collections.Generic.List<string[]> ReadAll() {
        if (disposed) throw new System.ObjectDisposedException("SafeSqlBoundReader");
        var rows=new System.Collections.Generic.List<string[]>(); long total=0;
        while (true) {
            short status=SQLFetch(statement);
            if (status == 100) break;
            Check(status);
            if (rows.Count >= MaxRows) throw new System.InvalidOperationException("row limit");
            var row=new string[buffers.Count];
            for (int i=0; i<row.Length; i++) {
                long bytes=System.IntPtr.Size == 8 ? System.Runtime.InteropServices.Marshal.ReadInt64(indicators[i]) : System.Runtime.InteropServices.Marshal.ReadInt32(indicators[i]);
                if (bytes == -1) { row[i]=null; continue; }
                if (bytes < 0 || bytes >= capacities[i] || (bytes & 1) != 0) throw new System.InvalidOperationException("incomplete bound value");
                if (diagnosticLongText[i]) {
                    bool endIsNull=System.Runtime.InteropServices.Marshal.ReadInt16(buffers[i], (int)bytes) == 0;
                    bool nextIsNull=bytes + 2 < capacities[i] && System.Runtime.InteropServices.Marshal.ReadInt16(buffers[i], (int)bytes + 2) == 0;
                    System.Console.WriteLine("diagnostic_clob_reported_units=" + (bytes / 2) + "; terminator_at_reported_end=" + endIsNull + "; terminator_one_unit_later=" + nextIsNull);
                }
                total += bytes; if (total > MaxBytes) throw new System.InvalidOperationException("result limit");
                row[i]=System.Runtime.InteropServices.Marshal.PtrToStringUni(buffers[i], (int)bytes / 2);
                new System.Text.UTF8Encoding(false, true).GetByteCount(row[i]);
                int characters=0;
                for (int j=0; j<row[i].Length; j++) { if (System.Char.IsHighSurrogate(row[i][j])) j++; if (++characters > MaxCellCharacters) throw new System.InvalidOperationException("cell character limit"); }
            }
            rows.Add(row);
        }
        return rows;
    }
    public void Dispose() {
        if (disposed) return;
        disposed=true;
        // Releasing the statement first ends every native buffer binding.
        if (statement != System.IntPtr.Zero) {
            short result=SQLFreeHandle(3, statement);
            if (result != 0 && result != 1) return; // leak rather than free buffers still owned by ODBC
            statement=System.IntPtr.Zero;
        }
        foreach (var p in buffers) System.Runtime.InteropServices.Marshal.FreeHGlobal(p);
        foreach (var p in indicators) System.Runtime.InteropServices.Marshal.FreeHGlobal(p);
    }
}
