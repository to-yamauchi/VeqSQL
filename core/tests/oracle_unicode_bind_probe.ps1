# Diagnostic only: binds a fixed, short test value before fetching. No credentials are logged.
function Invoke-OracleUnicodeBindProbe([string]$connectionString, [switch]$TestCancel, [switch]$TestReader, [switch]$TestBinaryLob) {
    $probeSource = @'
using System;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading.Tasks;
public static class SafeSqlOracleUnicodeProbe {
    [DllImport("odbc32.dll")] static extern short SQLAllocHandle(short type, IntPtr input, out IntPtr output);
    [DllImport("odbc32.dll")] static extern short SQLFreeHandle(short type, IntPtr handle);
    [DllImport("odbc32.dll")] static extern short SQLSetEnvAttr(IntPtr env, int attribute, IntPtr value, int length);
    [DllImport("odbc32.dll", CharSet=CharSet.Unicode, EntryPoint="SQLDriverConnectW")] static extern short SQLDriverConnect(IntPtr dbc, IntPtr window, string input, short inputLength, IntPtr output, short outputCapacity, IntPtr outputLength, short completion);
    [DllImport("odbc32.dll", CharSet=CharSet.Unicode, EntryPoint="SQLExecDirectW")] static extern short SQLExecDirect(IntPtr statement, string sql, int length);
    [DllImport("odbc32.dll")] static extern short SQLBindCol(IntPtr statement, ushort column, short type, IntPtr value, IntPtr size, IntPtr indicator);
    [DllImport("odbc32.dll")] static extern short SQLFetch(IntPtr statement);
    [DllImport("odbc32.dll")] static extern short SQLCancel(IntPtr statement);
    [DllImport("odbc32.dll")] static extern short SQLSetConnectAttr(IntPtr dbc, int attribute, IntPtr value, int length);
    [DllImport("odbc32.dll")] static extern short SQLEndTran(short type, IntPtr handle, short completion);
    [DllImport("odbc32.dll")] static extern short SQLGetData(IntPtr statement, ushort column, short type, IntPtr data, IntPtr size, IntPtr indicator);
    [DllImport("odbc32.dll", CharSet=CharSet.Unicode, EntryPoint="SQLGetDiagRecW")] static extern short SQLGetDiagRec(short type, IntPtr handle, short record, StringBuilder state, out int native, StringBuilder message, short capacity, out short length);
    [DllImport("odbc32.dll")] static extern short SQLDisconnect(IntPtr dbc);
    static void Check(short result, string operation) { if (result != 0 && result != 1) throw new InvalidOperationException(operation + " failed (ODBC " + result + ")"); }
    static void Execute(IntPtr dbc, string sql) {
        IntPtr stmt=IntPtr.Zero;
        try { Check(SQLAllocHandle(3, dbc, out stmt), "alloc fixture statement"); Check(SQLExecDirect(stmt, sql, -3), "execute fixture"); }
        finally { if (stmt != IntPtr.Zero) SQLFreeHandle(3, stmt); }
    }
    static string Scalar(IntPtr dbc, string sql) {
        IntPtr stmt=IntPtr.Zero, data=IntPtr.Zero, indicator=IntPtr.Zero;
        try {
            Check(SQLAllocHandle(3, dbc, out stmt), "alloc scalar statement");
            Check(SQLExecDirect(stmt, sql, -3), "execute scalar"); Check(SQLFetch(stmt), "fetch scalar");
            data=Marshal.AllocHGlobal(128); indicator=Marshal.AllocHGlobal(IntPtr.Size);
            Check(SQLGetData(stmt, 1, -8, data, new IntPtr(128), indicator), "read scalar");
            long bytes=IntPtr.Size == 8 ? Marshal.ReadInt64(indicator) : Marshal.ReadInt32(indicator);
            if (bytes < 0 || bytes >= 128 || bytes % 2 != 0) throw new InvalidOperationException("invalid scalar length");
            return Marshal.PtrToStringUni(data, (int)bytes / 2);
        } finally {
            if (stmt != IntPtr.Zero) SQLFreeHandle(3, stmt);
            if (data != IntPtr.Zero) Marshal.FreeHGlobal(data);
            if (indicator != IntPtr.Zero) Marshal.FreeHGlobal(indicator);
        }
    }
    public static void Run(string connection, bool testCancel, bool testReader, bool testBinaryLob) {
        IntPtr env=IntPtr.Zero, dbc=IntPtr.Zero, stmt=IntPtr.Zero, data=IntPtr.Zero, length=IntPtr.Zero, nullData=IntPtr.Zero, nullLength=IntPtr.Zero;
        bool connected=false;
        try {
            Check(SQLAllocHandle(1, IntPtr.Zero, out env), "alloc environment");
            Check(SQLSetEnvAttr(env, 200, new IntPtr(3), 0), "ODBC version");
            Check(SQLAllocHandle(2, env, out dbc), "alloc connection");
            Check(SQLDriverConnect(dbc, IntPtr.Zero, connection, -3, IntPtr.Zero, 0, IntPtr.Zero, 0), "connect"); connected=true;
            Check(SQLAllocHandle(3, dbc, out stmt), "alloc statement");
            Check(SQLExecDirect(stmt, "SELECT CAST(UNISTR('\\65E5\\672C\\8A9E\\D83D\\DE00') AS VARCHAR2(40 BYTE)), CAST(NULL AS VARCHAR2(40 BYTE)) FROM DUAL", -3), "execute");
            data=Marshal.AllocHGlobal(256); length=Marshal.AllocHGlobal(IntPtr.Size); nullData=Marshal.AllocHGlobal(256); nullLength=Marshal.AllocHGlobal(IntPtr.Size);
            Check(SQLBindCol(stmt, 1, -8, data, new IntPtr(256), length), "bind wide column");
            Check(SQLBindCol(stmt, 2, -8, nullData, new IntPtr(256), nullLength), "bind nullable column");
            Check(SQLFetch(stmt), "fetch");
            long bytes = IntPtr.Size == 8 ? Marshal.ReadInt64(length) : Marshal.ReadInt32(length);
            if (bytes < 0 || bytes >= 256 || bytes % 2 != 0) throw new InvalidOperationException("invalid bound length");
            string actual = Marshal.PtrToStringUni(data, (int)bytes / 2);
            if (actual != "\u65e5\u672c\u8a9e\ud83d\ude00") throw new InvalidOperationException("wide bound data differs");
            long nullIndicator = IntPtr.Size == 8 ? Marshal.ReadInt64(nullLength) : Marshal.ReadInt32(nullLength);
            if (nullIndicator != -1) throw new InvalidOperationException("null indicator differs");
            Console.WriteLine("oracle_bound_unicode=ok");
            if (testBinaryLob) {
                Check(SQLFreeHandle(3, stmt), "close unicode statement"); stmt=IntPtr.Zero;
                string[] expressions = {
                    "TO_CLOB('abc')",
                    "TO_CLOB(UNISTR('\\65E5\\672C\\8A9E'))",
                    "TO_CLOB(UNISTR('\\D83D\\DE00')) || RPAD(TO_CLOB('x'),99999,'x')",
                    "RPAD(TO_CLOB('x'),49999,'x') || TO_CLOB(UNISTR('\\65E5\\D83D\\DE00')) || RPAD(TO_CLOB('y'),49999,'y')",
                    "TO_CLOB('A') || TO_CLOB(CHR(0)) || TO_CLOB('B')"
                };
                string[] expectedValues = {
                    "abc", "\u65e5\u672c\u8a9e", "\ud83d\ude00" + new string('x', 99999),
                    new string('x', 49999) + "\u65e5\ud83d\ude00" + new string('y', 49999), "A\0B"
                };
                int failures=0;
                for (int caseIndex=0; caseIndex<expressions.Length; caseIndex++) {
                  Check(SQLAllocHandle(3, dbc, out stmt), "alloc binary CLOB statement");
                  Check(SQLExecDirect(stmt, "SELECT " + expressions[caseIndex] + " FROM DUAL", -3), "execute binary CLOB");
                  const int capacity=500000;
                  IntPtr blob=IntPtr.Zero, blobLength=IntPtr.Zero;
                  try {
                    blob=Marshal.AllocHGlobal(capacity); blobLength=Marshal.AllocHGlobal(IntPtr.Size);
                    Check(SQLBindCol(stmt, 1, -2, blob, new IntPtr(capacity), blobLength), "bind binary CLOB");
                    Check(SQLFetch(stmt), "fetch binary CLOB");
                    long blobBytes=IntPtr.Size == 8 ? Marshal.ReadInt64(blobLength) : Marshal.ReadInt32(blobLength);
                    if (blobBytes < 0 || blobBytes > capacity) throw new InvalidOperationException("invalid binary CLOB length");
                    var blobValue=new byte[(int)blobBytes]; Marshal.Copy(blob, blobValue, 0, blobValue.Length);
                    var expected=Encoding.UTF8.GetBytes(expectedValues[caseIndex]);
                    bool match=blobValue.Length == expected.Length;
                    if (match) for (int i=0; i<expected.Length; i++) if (blobValue[i] != expected[i]) { match=false; break; }
                    Console.WriteLine("oracle_clob_binary_case=" + caseIndex + "; bytes=" + blobBytes + "; expected=" + expected.Length + "; utf8_exact=" + match);
                    if (!match) failures++;
                  } finally {
                    Check(SQLFreeHandle(3, stmt), "close binary CLOB statement"); stmt=IntPtr.Zero;
                    if (blob != IntPtr.Zero) Marshal.FreeHGlobal(blob);
                    if (blobLength != IntPtr.Zero) Marshal.FreeHGlobal(blobLength);
                  }
                }
                if (failures != 0) throw new InvalidOperationException("binary CLOB differs from database UTF-8 in " + failures + " cases");
                IntPtr binaryData=IntPtr.Zero, binaryLength=IntPtr.Zero, wideData=IntPtr.Zero, wideLength=IntPtr.Zero;
                try {
                    Check(SQLAllocHandle(3, dbc, out stmt), "alloc mixed CLOB statement");
                    Check(SQLExecDirect(stmt, "SELECT payload, national FROM (SELECT 1 AS id, TO_CLOB(UNISTR('\\65E5\\D83D\\DE00')) AS payload, TO_NCLOB(UNISTR('\\672C\\D83D\\DE00')) AS national FROM DUAL UNION ALL SELECT 2, TO_CLOB(NULL), TO_NCLOB(NULL) FROM DUAL UNION ALL SELECT 3, TO_CLOB('A') || TO_CLOB(CHR(0)) || TO_CLOB('B'), TO_NCLOB('last') FROM DUAL) ORDER BY id", -3), "execute mixed CLOB");
                    binaryData=Marshal.AllocHGlobal(256); binaryLength=Marshal.AllocHGlobal(IntPtr.Size);
                    wideData=Marshal.AllocHGlobal(256); wideLength=Marshal.AllocHGlobal(IntPtr.Size);
                    Check(SQLBindCol(stmt, 1, -2, binaryData, new IntPtr(256), binaryLength), "bind mixed binary CLOB");
                    Check(SQLBindCol(stmt, 2, -8, wideData, new IntPtr(256), wideLength), "bind mixed wide NCLOB");
                    string[] expectedBinary={"\u65e5\ud83d\ude00", null, "A\0B"};
                    string[] expectedWide={"\u672c\ud83d\ude00", null, "last"};
                    var strictUtf8=new UTF8Encoding(false, true);
                    for (int i=0; i<expectedBinary.Length; i++) {
                        if (SQLFetch(stmt) != 0) throw new InvalidOperationException("mixed CLOB fetch incomplete");
                        long binaryBytes=IntPtr.Size == 8 ? Marshal.ReadInt64(binaryLength) : Marshal.ReadInt32(binaryLength);
                        long wideBytes=IntPtr.Size == 8 ? Marshal.ReadInt64(wideLength) : Marshal.ReadInt32(wideLength);
                        if (expectedBinary[i] == null) {
                            if (binaryBytes != -1 || wideBytes != -1) throw new InvalidOperationException("mixed CLOB NULL differs");
                            continue;
                        }
                        if (binaryBytes < 0 || binaryBytes > 256 || wideBytes < 0 || wideBytes >= 256 || (wideBytes & 1) != 0) throw new InvalidOperationException("mixed CLOB length invalid");
                        var value=new byte[(int)binaryBytes]; Marshal.Copy(binaryData, value, 0, value.Length);
                        if (strictUtf8.GetString(value) != expectedBinary[i] || Marshal.PtrToStringUni(wideData, (int)wideBytes / 2) != expectedWide[i]) throw new InvalidOperationException("mixed CLOB value differs");
                    }
                    if (SQLFetch(stmt) != 100) throw new InvalidOperationException("mixed CLOB row count differs");
                    Console.WriteLine("oracle_clob_binary_mixed_rows=ok");
                    Check(SQLFreeHandle(3, stmt), "close mixed CLOB statement"); stmt=IntPtr.Zero;
                    Check(SQLAllocHandle(3, dbc, out stmt), "alloc bounded CLOB statement");
                    Check(SQLExecDirect(stmt, "SELECT TO_CLOB('1234567890') FROM DUAL", -3), "execute bounded CLOB");
                    Check(SQLBindCol(stmt, 1, -2, binaryData, new IntPtr(5), binaryLength), "bind bounded CLOB");
                    short boundedStatus=SQLFetch(stmt);
                    long boundedBytes=IntPtr.Size == 8 ? Marshal.ReadInt64(binaryLength) : Marshal.ReadInt32(binaryLength);
                    if (boundedStatus != 1 || (boundedBytes <= 5 && boundedBytes != -4)) throw new InvalidOperationException("CLOB truncation was not detectable");
                    Console.WriteLine("oracle_clob_binary_truncation_detected=ok");
                } finally {
                    if (stmt != IntPtr.Zero) { Check(SQLFreeHandle(3, stmt), "close mixed CLOB statement"); stmt=IntPtr.Zero; }
                    if (binaryData != IntPtr.Zero) Marshal.FreeHGlobal(binaryData);
                    if (binaryLength != IntPtr.Zero) Marshal.FreeHGlobal(binaryLength);
                    if (wideData != IntPtr.Zero) Marshal.FreeHGlobal(wideData);
                    if (wideLength != IntPtr.Zero) Marshal.FreeHGlobal(wideLength);
                }
            }
            if (testReader) {
                Check(SQLFreeHandle(3, stmt), "close unicode statement"); stmt=IntPtr.Zero;
                using (var reader = new SafeSqlBoundReader(dbc, "SELECT CAST(UNISTR('\\65E5\\672C\\8A9E\\D83D\\DE00') AS VARCHAR2(40 BYTE)) AS LABEL, CAST(NULL AS VARCHAR2(40 BYTE)) AS MISSING, CAST(1234567890123456789012345678.1234567891 AS NUMBER(38,10)) AS AMOUNT FROM DUAL UNION ALL SELECT CAST('A' AS VARCHAR2(40 BYTE)), CAST('B' AS VARCHAR2(40 BYTE)), CAST(0 AS NUMBER(38,10)) FROM DUAL")) {
                    var values=reader.ReadAll();
                    if (reader.Columns.Count != 3 || values.Count != 2 || reader.Columns[0] != "LABEL" || values[0][0] != "\u65e5\u672c\u8a9e\ud83d\ude00" || values[0][1] != null || values[0][2] != "1234567890123456789012345678.1234567891" || values[1][0] != "A" || values[1][1] != "B") throw new InvalidOperationException("bound reader values differ");
                }
                bool longTextRejected=false;
                try { using (var reader = new SafeSqlBoundReader(dbc, "SELECT TO_CLOB('x') FROM DUAL")) { reader.ReadAll(); } }
                catch (InvalidOperationException error) { if (error.Message != "long text Unicode safety unverified") throw; longTextRejected=true; }
                if (!longTextRejected) throw new InvalidOperationException("unverified CLOB was not rejected");
                Console.WriteLine("oracle_unverified_clob_rejected=ok");
                using (var reader = new SafeSqlBoundReader(dbc, "SELECT RPAD(TO_CLOB('x'),5000,'x') FROM DUAL", true)) {
                    var rows=reader.ReadAll(); if (rows.Count != 1 || rows[0][0] != new string('x', 5000)) throw new InvalidOperationException("long text differs");
                }
                bool clobExact=false;
                using (var reader = new SafeSqlBoundReader(dbc, "SELECT TO_CLOB(UNISTR('\\D83D\\DE00')) || RPAD(TO_CLOB('x'),99999,'x') FROM DUAL", true)) {
                    var rows=reader.ReadAll();
                    clobExact=rows.Count == 1 && rows[0][0] == "\ud83d\ude00" + new string('x', 99999);
                    Console.WriteLine("oracle_clob_type=" + reader.Types[0] + "; exact=" + clobExact);
                    if (!clobExact) {
                        Console.WriteLine("oracle_clob_expected_units=100001; actual_units=" + (rows.Count == 1 && rows[0][0] != null ? rows[0][0].Length.ToString() : "unavailable") + "; prefix_matches=" + (rows.Count == 1 && rows[0][0] != null && rows[0][0].StartsWith("\ud83d\ude00")));
                        Console.WriteLine("oracle_clob_database_prefix=" + Scalar(dbc, "SELECT DUMP(DBMS_LOB.SUBSTR(TO_CLOB(UNISTR('\\D83D\\DE00')) || RPAD(TO_CLOB('x'),99999,'x'),2,1),1016) FROM DUAL"));
                    }
                }
                bool nclobExact=false;
                using (var reader = new SafeSqlBoundReader(dbc, "SELECT TO_NCLOB(TO_CLOB(UNISTR('\\D83D\\DE00')) || RPAD(TO_CLOB('x'),99999,'x')) FROM DUAL")) {
                    var rows=reader.ReadAll();
                    nclobExact=rows.Count == 1 && rows[0][0] == "\ud83d\ude00" + new string('x', 99999);
                    Console.WriteLine("oracle_nclob_type=" + reader.Types[0] + "; exact=" + nclobExact);
                }
                bool rejected=false;
                try { using (var reader = new SafeSqlBoundReader(dbc, "SELECT RPAD(TO_CLOB('x'),100001,'x') FROM DUAL", true)) { reader.ReadAll(); } }
                catch (InvalidOperationException error) { if (error.Message != "cell character limit" && error.Message != "incomplete bound value") throw; rejected=true; }
                if (!rejected) throw new InvalidOperationException("oversized value was not rejected");
                Console.WriteLine("oracle_oversized_value_rejected=ok");
                if (!clobExact || !nclobExact) throw new InvalidOperationException("supplementary LOB text differs");
                Console.WriteLine("oracle_bound_reader_long_text_and_limits=ok");
            }
            if (testCancel) {
                Check(SQLFreeHandle(3, stmt), "close unicode statement"); stmt=IntPtr.Zero;
                Execute(dbc, "CREATE TABLE safesql_bind_cancel_tx (id NUMBER(9), label VARCHAR2(100 BYTE))");
                Check(SQLSetConnectAttr(dbc, 102, IntPtr.Zero, 0), "disable autocommit");
                Execute(dbc, "INSERT INTO safesql_bind_cancel_tx VALUES (1,UNISTR('\\65E5\\672C\\8A9E\\D83D\\DE00'))");
                Check(SQLAllocHandle(3, dbc, out stmt), "alloc cancellable statement");
                IntPtr active=stmt;
                var running=Task.Factory.StartNew(() => {
                    short result=SQLExecDirect(active, "SELECT SUM(a.n*b.n) FROM (SELECT LEVEL n FROM dual CONNECT BY LEVEL<=100000) a CROSS JOIN (SELECT LEVEL n FROM dual CONNECT BY LEVEL<=100000) b", -3);
                    var state=new StringBuilder(6); var message=new StringBuilder(1024); int native; short count;
                    short diagnostic=SQLGetDiagRec(3, active, 1, state, out native, message, 1024, out count);
                    return Tuple.Create(result, diagnostic, state.ToString(), native);
                });
                if (running.Wait(1000)) throw new InvalidOperationException("heavy query completed before cancellation test");
                var cancel=Task.Factory.StartNew(() => SQLCancel(active));
                if (!cancel.Wait(15000)) { Console.Error.WriteLine("cancel request timed out; state unknown"); Environment.Exit(3); }
                if (!running.Wait(15000)) { Console.Error.WriteLine("query completion timed out; state unknown"); Environment.Exit(3); }
                Check(cancel.Result, "cancel request");
                var stopped=running.Result;
                if (stopped.Item1 != -1 || (stopped.Item2 != 0 && stopped.Item2 != 1) || (stopped.Item3 != "HY008" && stopped.Item4 != 1013)) throw new InvalidOperationException("query cancellation was not confirmed");
                Check(SQLFreeHandle(3, stmt), "close cancelled statement"); stmt=IntPtr.Zero;
                if (Scalar(dbc, "SELECT COUNT(*) FROM safesql_bind_cancel_tx WHERE label=UNISTR('\\65E5\\672C\\8A9E\\D83D\\DE00')") != "1") throw new InvalidOperationException("uncommitted value unavailable after cancellation");
                Check(SQLEndTran(2, dbc, 1), "rollback");
                if (Scalar(dbc, "SELECT COUNT(*) FROM safesql_bind_cancel_tx") != "0") throw new InvalidOperationException("rollback not verified");
                Check(SQLSetConnectAttr(dbc, 102, new IntPtr(1), 0), "restore autocommit");
                Execute(dbc, "DROP TABLE safesql_bind_cancel_tx PURGE");
                Console.WriteLine("oracle_sqlcancel_same_transaction_rollback=ok");
            }
        } finally {
            if (stmt != IntPtr.Zero) SQLFreeHandle(3, stmt);
            if (connected) SQLDisconnect(dbc);
            if (dbc != IntPtr.Zero) SQLFreeHandle(2, dbc);
            if (env != IntPtr.Zero) SQLFreeHandle(1, env);
            if (data != IntPtr.Zero) Marshal.FreeHGlobal(data);
            if (length != IntPtr.Zero) Marshal.FreeHGlobal(length);
            if (nullData != IntPtr.Zero) Marshal.FreeHGlobal(nullData);
            if (nullLength != IntPtr.Zero) Marshal.FreeHGlobal(nullLength);
        }
    }
}
'@
    $readerSource = [System.IO.File]::ReadAllText((Join-Path $PSScriptRoot 'oracle_bound_reader.cs'), [System.Text.Encoding]::UTF8)
    Add-Type -TypeDefinition ($probeSource + "`n" + $readerSource)
    [SafeSqlOracleUnicodeProbe]::Run($connectionString, [bool]$TestCancel, [bool]$TestReader, [bool]$TestBinaryLob)
}
