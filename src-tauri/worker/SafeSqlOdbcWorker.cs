// Windows database worker. Access ODBC and Oracle managed connections are isolated
// from the UI process; release builds exclude diagnostic hooks.
// Input uses tab-separated commands; connection strings and SQL are base64 over stdin.
using System;
using System.Data.Odbc;
using System.Data.Common;
using System.Data;
using System.Collections.Generic;
using System.Globalization;
using System.Text;
using System.Threading.Tasks;
using System.Web.Script.Serialization;

[assembly: System.Reflection.AssemblyTitle("VeqSQL ODBC Worker")]
[assembly: System.Reflection.AssemblyProduct("VeqSQL")]

static class WorkerProvider {
    public static void Bootstrap() {
#if SAFESQL_ORACLE_MANAGED
        AppDomain.CurrentDomain.AssemblyResolve += (sender,args) => {
            var requested=new System.Reflection.AssemblyName(args.Name);
            var assembly=System.Reflection.Assembly.GetExecutingAssembly();
            using(var resource=assembly.GetManifestResourceStream("VeqSQL.Oracle."+requested.Name+".dll")) {
                if(resource==null)return null;
                using(var buffer=new System.IO.MemoryStream()){resource.CopyTo(buffer);return System.Reflection.Assembly.Load(buffer.ToArray());}
            }
        };
#endif
    }
    public static DbConnection CreateConnection(string text) {
        var settings=new OdbcConnectionStringBuilder(text);
        if(settings.Driver.Trim().TrimStart('{').StartsWith("Oracle",StringComparison.OrdinalIgnoreCase)) {
#if SAFESQL_ORACLE_MANAGED
            return OracleProvider.CreateConnection(settings);
#else
            throw new NotSupportedException("Oracle provider is not included in this worker");
#endif
        }
        return new OdbcConnection(text);
    }
    public static bool IsOracle(DbConnection value) { return value!=null && value.GetType().FullName=="Oracle.ManagedDataAccess.Client.OracleConnection"; }
    public static void AfterOpen(DbConnection value) {
#if SAFESQL_ORACLE_MANAGED
        if(IsOracle(value))OracleProvider.AfterOpen(value);
#endif
    }
    public static DbParameter AddWithValue(this DbParameterCollection parameters,string name,object value) {
        DbParameter parameter;
#if SAFESQL_ORACLE_MANAGED
        if(parameters.GetType().FullName=="Oracle.ManagedDataAccess.Client.OracleParameterCollection") parameter=OracleProvider.Parameter(value);
        else
#endif
        parameter=new OdbcParameter(name,value);
        parameters.Add(parameter);return parameter;
    }
    public static DbParameter Add(this DbParameterCollection parameters,string name,OdbcType type) {
        DbParameter parameter;
#if SAFESQL_ORACLE_MANAGED
        if(parameters.GetType().FullName=="Oracle.ManagedDataAccess.Client.OracleParameterCollection")parameter=OracleProvider.Parameter(DBNull.Value);
        else
#endif
        {var odbc=new OdbcParameter(name,type);parameters.Add(odbc);return odbc;}
        parameter.DbType=type==OdbcType.Numeric?DbType.Decimal:type==OdbcType.Image?DbType.Binary:type==OdbcType.Bit?DbType.Boolean:DbType.String;
        parameters.Add(parameter);return parameter;
    }
    public static void Prepare(DbCommand command) {
#if SAFESQL_ORACLE_MANAGED
        if(IsOracle(command.Connection))OracleProvider.Prepare(command);
#endif
    }
    public static string Number(DbDataReader reader,int ordinal) {
#if SAFESQL_ORACLE_MANAGED
        return OracleProvider.Number(reader,ordinal);
#else
        throw new NotSupportedException();
#endif
    }
}

public static class SafeSqlOdbcWorker {
    sealed class StageFailure : Exception {
        public readonly string Code;
        public StageFailure(string code) { Code = code; }
    }
    sealed class Execution {
        public string Id;
        public DbCommand Command;
        public bool StopRequested;
        public bool QueryFinished;
        public Task CancelTask;
        public bool Rows;
        public bool Streaming;
        public bool StageAccess;
        public bool StageOracle;
        public string StageTable;
        public int MaxRows;
        public bool NonQuery;
        public bool OracleRoutine;
        public bool OracleColumns;
    }
    static readonly object Gate = new object();
    static readonly object OutputGate = new object();
    static DbConnection connection;
    static DbTransaction transaction;
    static Execution active;
    static bool controlActive;
    static bool uncertain;
    static bool transactionBroken;

    static void Send(string message) {
        lock (OutputGate) { Console.WriteLine(message); Console.Out.Flush(); }
    }
    static string Decode(string text) { return Encoding.UTF8.GetString(Convert.FromBase64String(text)); }
    static string Encode(string text) { return Convert.ToBase64String(Encoding.UTF8.GetBytes(text)); }
    // Only types whose values can be staged without changing their meaning are accepted.
    // Date/time also requires a same-row subsecond precision check before use.
    static string AccessStageAffinity(string name, Type type) {
        if (name == null || type == null) return null;
        switch (name.ToUpperInvariant()) {
            case "BIT": return type == typeof(bool) ? "integer" : null;
            case "TINYINT": return type == typeof(byte) ? "integer" : null;
            case "SMALLINT": return type == typeof(short) ? "integer" : null;
            case "INTEGER": return type == typeof(int) ? "integer" : null;
            case "BIGINT": return type == typeof(long) ? "integer" : null;
            case "REAL": return type == typeof(float) ? "real" : null;
            case "FLOAT": case "DOUBLE": return type == typeof(double) ? "real" : null;
            case "CHAR": case "VARCHAR": case "LONGCHAR": case "WCHAR": case "WVARCHAR": case "WLONGVARCHAR":
                return type == typeof(string) ? "text" : null;
            case "DATE": case "TIME": case "DATETIME": case "TIMESTAMP":
                return type == typeof(DateTime) ? "datetime" : null;
            case "BINARY": case "VARBINARY": case "LONGVARBINARY": case "LONGBINARY":
                return type == typeof(byte[]) ? "binary" : null;
            default: return null;
        }
    }
    static string CanonicalDecimal(string text) {
        if (text.Length == 0 || text.Length > 100) throw new FormatException();
        bool negative = text[0] == '-';
        if (text[0] == '-' || text[0] == '+') text = text.Substring(1);
        var parts = text.Split('.');
        if (parts.Length > 2 || parts[0].Length == 0 || (parts.Length == 2 && parts[1].Length == 0)) throw new FormatException();
        foreach (var part in parts) foreach (char c in part) if (c < '0' || c > '9') throw new FormatException();
        string whole = parts[0].TrimStart('0');
        if (whole.Length == 0) whole = "0";
        string fraction = parts.Length == 2 ? parts[1].TrimEnd('0') : "";
        string result = whole + (fraction.Length == 0 ? "" : "." + fraction);
        return negative && result != "0" ? "-" + result : result;
    }
    static decimal ExactDecimal(string text) {
        string original = CanonicalDecimal(text);
        var value = Decimal.Parse(text, NumberStyles.AllowLeadingSign | NumberStyles.AllowDecimalPoint, CultureInfo.InvariantCulture);
        if (CanonicalDecimal(value.ToString(CultureInfo.InvariantCulture)) != original) throw new OverflowException();
        return value;
    }
    static void StartQuery(string id, string sql, bool rows, bool nonQuery, string[] parameters, bool oracleColumns = false, bool streaming = false, int maxRows = 100000, string stageTable = null, bool stageOracle = false, bool oracleRoutine = false) {
        lock (Gate) {
            if (connection == null) { Send("EXEC\t" + id + "\tDISCONNECTED"); return; }
            if (active != null || controlActive) { Send("EXEC\t" + id + "\tBUSY"); return; }
            if (uncertain) { Send("EXEC\t" + id + "\tSTATE_UNKNOWN"); return; }
            if (oracleRoutine && !WorkerProvider.IsOracle(connection)) { Send("EXEC\t" + id + "\tPARAMETER_REJECTED"); return; }
            var command = connection.CreateCommand();
            command.Transaction = transaction;
            command.CommandTimeout = 0;
            command.CommandText = sql;
            try {
                foreach (string parameter in parameters) {
                    if (parameter == "N:") command.Parameters.AddWithValue("", DBNull.Value);
                    else if (parameter.StartsWith("S:")) {
                        var text = Decode(parameter.Substring(2));
                        if (text.Length > 4000) command.Parameters.Add("", OdbcType.NText).Value = text;
                        else command.Parameters.AddWithValue("", text);
                    }
                    else if (parameter.StartsWith("B:")) command.Parameters.Add("", OdbcType.Image).Value = Convert.FromBase64String(parameter.Substring(2));
                    else if (parameter.StartsWith("I:")) command.Parameters.AddWithValue("", Int32.Parse(Decode(parameter.Substring(2)), CultureInfo.InvariantCulture));
                    else if (parameter.StartsWith("L:")) {
                        // Oracle ODBC may reject SQL_BIGINT. A signed 64-bit integer
                        // fits exactly in decimal(19,0), without a floating conversion.
                        long integer = Int64.Parse(Decode(parameter.Substring(2)), CultureInfo.InvariantCulture);
                        var number = command.Parameters.Add("", OdbcType.Numeric);
                        number.Precision = 19; number.Scale = 0; number.Value = (decimal)integer;
                    }
                    else if (parameter.StartsWith("F:")) {
                        var number = Double.Parse(Decode(parameter.Substring(2)), NumberStyles.Float, CultureInfo.InvariantCulture);
                        if (Double.IsNaN(number) || Double.IsInfinity(number)) throw new FormatException();
                        command.Parameters.AddWithValue("", number);
                    }
                    else if (parameter.StartsWith("T:")) {
                        var boolean = Decode(parameter.Substring(2));
                        if (boolean != "0" && boolean != "1") throw new FormatException();
                        command.Parameters.Add("", OdbcType.Bit).Value = boolean == "1";
                    }
                    else if (parameter.StartsWith("D:")) command.Parameters.AddWithValue("", ExactDecimal(Decode(parameter.Substring(2))));
                    else throw new FormatException();
                }
                if (!oracleRoutine) WorkerProvider.Prepare(command);
            } catch { command.Dispose(); throw; }
            var run = new Execution { Id = id, Command = command, Rows = rows, NonQuery = nonQuery, OracleColumns = oracleColumns, Streaming = streaming, MaxRows = maxRows, OracleRoutine = oracleRoutine, StageAccess = stageTable != null && !stageOracle, StageOracle = stageOracle, StageTable = stageTable };
            active = run;
            Send("EXEC\t" + id + "\tSTARTED");
            Task.Run(() => Execute(run));
        }
    }
    static void StartMetadata(string id, string kind) {
        if (WorkerProvider.IsOracle(connection)) {
            string sql;
            if(kind=="OracleColumns")sql="SELECT OWNER AS TABLE_SCHEM,TABLE_NAME,COLUMN_NAME,DATA_TYPE AS TYPE_NAME,COLUMN_ID AS ORDINAL_POSITION FROM ALL_TAB_COLUMNS ORDER BY OWNER,TABLE_NAME,COLUMN_ID";
            else if(kind=="OracleTables")sql="SELECT OWNER AS TABLE_SCHEM,TABLE_NAME,'TABLE' AS TABLE_TYPE FROM ALL_TABLES ORDER BY OWNER,TABLE_NAME";
            else if(kind=="OracleViews")sql="SELECT OWNER AS TABLE_SCHEM,VIEW_NAME AS TABLE_NAME,'VIEW' AS TABLE_TYPE FROM ALL_VIEWS ORDER BY OWNER,VIEW_NAME";
            else {Send("EXEC\t"+id+"\tSTATE_UNKNOWN");return;}
            StartQuery(id,sql,true,false,new string[0],true);return;
        }
        if (kind == "OracleColumns") {
            StartQuery(id, "SELECT OWNER, TABLE_NAME, COLUMN_NAME, DATA_TYPE, COLUMN_ID FROM ALL_TAB_COLUMNS ORDER BY OWNER, TABLE_NAME, COLUMN_ID", true, false, new string[0], true);
            return;
        }
        lock (Gate) {
            if (connection == null) { Send("EXEC\t" + id + "\tDISCONNECTED"); return; }
            if (active != null || controlActive) { Send("EXEC\t" + id + "\tBUSY"); return; }
            if (uncertain) { Send("EXEC\t" + id + "\tSTATE_UNKNOWN"); return; }
            if (kind != "Tables" && kind != "Views" && kind != "Columns" && kind != "OracleColumns" && kind != "OracleTables" && kind != "OracleViews") { Send("EXEC\t" + id + "\tSTATE_UNKNOWN"); return; }
            var run = new Execution { Id = id };
            active = run;
            Send("EXEC\t" + id + "\tSTARTED");
            Task.Run(() => {
                string json = null;
                bool success = false;
                try {
                    string[] names = kind == "OracleTables" || kind == "OracleViews" ? new [] { "TABLE_SCHEM", "TABLE_NAME", "TABLE_TYPE" } : kind == "Tables" || kind == "Views" ? new [] { "TABLE_NAME", "TABLE_TYPE" } : new [] { "TABLE_NAME", "COLUMN_NAME", "TYPE_NAME", "ORDINAL_POSITION" };
                    string collection = kind == "OracleTables" ? "Tables" : kind == "OracleViews" ? "Views" : kind;
                    DataTable data = connection.GetSchema(collection);
                    var rows = new List<object[]>();
                    int bytes = 0;
                    foreach (DataRow row in data.Rows) {
                        if (rows.Count >= 100000) throw new InvalidOperationException();
                        var values = new object[names.Length];
                        for (int i = 0; i < names.Length; i++) {
                            if (!data.Columns.Contains(names[i])) throw new InvalidOperationException();
                            object value = row[names[i]];
                            bytes += value == DBNull.Value ? 0 : Encoding.UTF8.GetByteCount(Convert.ToString(value, CultureInfo.InvariantCulture));
                            if (bytes > 1024 * 1024) throw new InvalidOperationException();
                            values[i] = Cell(value);
                        }
                        rows.Add(values);
                    }
                    json = new JavaScriptSerializer { MaxJsonLength = 16 * 1024 * 1024 }.Serialize(new { columns = names, rows = rows, truncated = false });
                    success = true;
                } catch { }
                lock (Gate) {
                    run.QueryFinished = true;
                    if (run.StopRequested || !success) uncertain = true;
                    active = null;
                    Send("RESULT\t" + id + "\t" + (run.StopRequested ? "UNKNOWN" : success ? "OK\t" + Encode(json) : "ERROR_UNKNOWN"));
                }
            });
        }
    }
    static object Cell(object value) {
        if (value == null || value == DBNull.Value) return new { t = "null", v = (string)null };
        if (value is byte[]) return new { t = "binary", v = ((byte[])value).Length.ToString(CultureInfo.InvariantCulture) };
        if (value is bool) return new { t = "bool", v = ((bool)value) ? "true" : "false" };
        if (value is DateTime) return new { t = "datetime", v = ((DateTime)value).ToString("o", CultureInfo.InvariantCulture) };
        if (value is decimal) return new { t = "decimal", v = ((decimal)value).ToString(CultureInfo.InvariantCulture) };
        if (value is byte || value is short || value is int || value is long) return new { t = "integer", v = Convert.ToString(value, CultureInfo.InvariantCulture) };
        if (value is float || value is double) return new { t = "float", v = Convert.ToString(value, CultureInfo.InvariantCulture) };
        return new { t = "text", v = Convert.ToString(value, CultureInfo.InvariantCulture) };
    }
    static string ReadOracleColumns(DbCommand command) {
        var names = new List<string>();
        var rows = new List<object[]>();
        int bytes = 0;
        using (var reader = command.ExecuteReader()) {
            for(int i=0;i<reader.FieldCount;i++)names.Add(reader.GetName(i));
            while (reader.Read()) {
                if (rows.Count >= 100000) throw new InvalidOperationException();
                var values = new object[names.Count];
                for (int i = 0; i < values.Length; i++) {
                    object value = reader.GetFieldType(i)==typeof(decimal) && WorkerProvider.IsOracle(command.Connection) ? (object)WorkerProvider.Number(reader,i) ?? DBNull.Value : reader.GetValue(i);
                    bytes += value == DBNull.Value ? 0 : Encoding.UTF8.GetByteCount(Convert.ToString(value, CultureInfo.InvariantCulture));
                    if (bytes > 16 * 1024 * 1024) throw new InvalidOperationException();
                    values[i] = Cell(value);
                }
                rows.Add(values);
            }
        }
        return new JavaScriptSerializer { MaxJsonLength = 64 * 1024 * 1024 }.Serialize(new { columns = names, rows = rows, truncated = false });
    }
    static string ReadText(DbDataReader reader, int ordinal, out bool clipped) {
#if SAFESQL_ORACLE_MANAGED
        if(reader is Oracle.ManagedDataAccess.Client.OracleDataReader)return OracleProvider.Text(reader,ordinal,100000,out clipped);
#endif
        // 100,000 Unicode scalar values can occupy up to 200,000 UTF-16 code units.
        var buffer = new char[4096];
        var text = new StringBuilder();
        long offset = 0;
        while (text.Length < 200002) {
            int remaining = Math.Min(buffer.Length, 200002 - text.Length);
            long count = reader.GetChars(ordinal, offset, buffer, 0, remaining);
            if (count == 0) break;
            text.Append(buffer, 0, (int)count);
            offset += count;
        }
        string raw = text.ToString();
        int pos = 0, scalars = 0;
        while (pos < raw.Length && scalars < 100000) {
            if (Char.IsHighSurrogate(raw[pos]) && pos + 1 < raw.Length && Char.IsLowSurrogate(raw[pos + 1])) pos += 2;
            else pos++;
            scalars++;
        }
        clipped = pos < raw.Length;
        return clipped ? raw.Substring(0, pos) + "…(切り詰め)" : raw;
    }
    static string ReadExactDecimal(DbDataReader reader, int ordinal) {
        // GetChars asks the driver for a character conversion without using .NET Decimal.
        // Reject unexpected formats and truncation rather than guessing a numeric value.
        bool clipped;
        var value = ReadText(reader, ordinal, out clipped);
        if (clipped) throw new InvalidOperationException("Numeric value exceeds limit");
        if (value.StartsWith(".")) value = "0" + value;
        else if (value.StartsWith("-.")) value = "-0" + value.Substring(1);
        try { CanonicalDecimal(value); }
        catch {
#if SAFESQL_WORKER_TEST
            if (Environment.GetEnvironmentVariable("SAFESQL_WORKER_TEST_ERRORS") == "1") {
                var shape = new StringBuilder();
                foreach (char c in value) shape.Append(c >= '0' && c <= '9' ? 'D' : c == '.' ? '.' : c == ',' ? ',' : c == '-' ? '-' : '?');
                Console.Error.WriteLine("numeric_shape=" + shape);
            }
#endif
            throw;
        }
        return value;
    }
    static string ReadNullableDecimal(DbDataReader reader, int ordinal) {
#if SAFESQL_ORACLE_MANAGED
        if(reader is Oracle.ManagedDataAccess.Client.OracleDataReader)return WorkerProvider.Number(reader,ordinal);
#endif
        // IsDBNull on a numeric column can cache a rounded .NET Decimal. Read text first.
        try { return ReadExactDecimal(reader, ordinal); }
        catch {
            if (reader.IsDBNull(ordinal)) return null;
            throw;
        }
    }
    static string StageIdentifier(string value) {
        if (String.IsNullOrEmpty(value) || value.IndexOfAny(new[] { '[', ']', '\0' }) >= 0) throw new InvalidOperationException("Access identifier cannot be safely quoted");
        return "[" + value + "]";
    }
    static string ReadStageText(DbDataReader reader, int ordinal) {
        var buffer = new char[4096]; var text = new StringBuilder(); long offset = 0;
        while (text.Length <= 1000000) {
            int available = Math.Min(buffer.Length, 1000001 - text.Length);
            long count = reader.GetChars(ordinal, offset, buffer, 0, available);
            if (count == 0) break;
            text.Append(buffer, 0, (int)count); offset += count;
        }
        if (text.Length > 1000000) throw new StageFailure("LIMIT");
        string value = text.ToString();
        new UTF8Encoding(false, true).GetByteCount(value);
        return value;
    }
    static byte[] ReadStageBinary(DbDataReader reader, int ordinal) {
        long length = reader.GetBytes(ordinal, 0, null, 0, 0);
        if (length < 0 || length > 1000000) throw new StageFailure("LIMIT");
        var bytes = new byte[(int)length]; int offset = 0;
        while (offset < bytes.Length) {
            long count = reader.GetBytes(ordinal, offset, bytes, offset, bytes.Length - offset);
            if (count <= 0 || count > bytes.Length - offset) throw new StageFailure("DATA");
            offset += (int)count;
        }
        return bytes;
    }
    static string ReadAccessStage(DbCommand command, Execution run) {
        string table = StageIdentifier(run.StageTable);
        var names = new List<string>(); var affinities = new List<string>(); var types = new List<Type>();
        using (var reader = command.ExecuteReader(CommandBehavior.SequentialAccess)) {
            if (reader.FieldCount == 0 || reader.FieldCount > 1024) throw new StageFailure("LIMIT");
            for (int i = 0; i < reader.FieldCount; i++) {
                string name = reader.GetName(i); StageIdentifier(name);
                Type type = reader.GetFieldType(i); string affinity = AccessStageAffinity(reader.GetDataTypeName(i), type);
                if (affinity == null) throw new StageFailure("TYPE");
                names.Add(name); types.Add(type); affinities.Add(affinity);
            }
        }
        var projected = new List<string>(); var checks = new List<string>();
        for (int i = 0; i < names.Count; i++) {
            string name = StageIdentifier(names[i]); projected.Add(name);
            if (affinities[i] == "datetime") {
                string col = "IIF(" + name + " IS NULL, #1899-12-30#, " + name + ")";
                checks.Add("(CDbl(" + col + ") = CDbl(DateSerial(Year(" + col + "),Month(" + col + "),Day(" + col + ")) + TimeSerial(Hour(" + col + "),Minute(" + col + "),Second(" + col + "))))");
            }
        }
        command.CommandText = "SELECT " + String.Join(", ", projected.ToArray()) + (checks.Count == 0 ? "" : ", " + String.Join(", ", checks.ToArray())) + " FROM " + table;
        var rows = new List<object[]>(); int chunks = 0, countRows = 0; long total = 0, chunkBytes = 0;
        var serializer = new JavaScriptSerializer { MaxJsonLength = 16 * 1024 * 1024 };
        using (var reader = command.ExecuteReader(CommandBehavior.SequentialAccess)) {
            if (reader.FieldCount != names.Count + checks.Count) throw new StageFailure("SCHEMA");
            for (int i = 0; i < names.Count; i++) {
                if (reader.GetName(i) != names[i] || reader.GetFieldType(i) != types[i] || AccessStageAffinity(reader.GetDataTypeName(i), types[i]) != affinities[i]) throw new StageFailure("SCHEMA");
            }
            while (reader.Read()) {
                lock (Gate) { if (run.StopRequested) break; }
                if (countRows >= 100000) throw new StageFailure("LIMIT");
                long size = (long)names.Count * 64 + 32; var row = new object[names.Count];
                for (int i = 0; i < names.Count; i++) {
                    if (reader.IsDBNull(i)) { row[i] = new { t = "null", v = (string)null }; continue; }
                    switch (affinities[i]) {
                        case "integer":
                            long n = types[i] == typeof(bool) ? (reader.GetBoolean(i) ? -1L : 0L) : Convert.ToInt64(reader.GetValue(i), CultureInfo.InvariantCulture);
                            row[i] = new { t = "integer", v = n.ToString(CultureInfo.InvariantCulture) }; break;
                        case "real":
                            double number = Convert.ToDouble(reader.GetValue(i), CultureInfo.InvariantCulture);
                            if (Double.IsNaN(number) || Double.IsInfinity(number)) throw new StageFailure("DATA");
                            row[i] = new { t = "real", v = number.ToString("R", CultureInfo.InvariantCulture) }; break;
                        case "text":
                            string text = ReadStageText(reader, i); size += Encoding.UTF8.GetByteCount(text);
                            row[i] = new { t = "text", v = text }; break;
                        case "datetime":
                            string date = reader.GetDateTime(i).ToString("yyyy-MM-dd HH:mm:ss", CultureInfo.InvariantCulture); size += Encoding.UTF8.GetByteCount(date);
                            row[i] = new { t = "text", v = date }; break;
                        case "binary":
                            byte[] binary = ReadStageBinary(reader, i); size += binary.Length;
                            row[i] = new { t = "binary", v = Convert.ToBase64String(binary) }; break;
                        default: throw new StageFailure("TYPE");
                    }
                    if (size > 4L * 1024 * 1024 || size > 64L * 1024 * 1024 - total) throw new StageFailure("LIMIT");
                }
                for (int i = 0; i < checks.Count; i++) {
                    int col = names.Count + i;
                    if (reader.IsDBNull(col)) throw new StageFailure("PRECISION");
                    int exact = Convert.ToInt32(reader.GetValue(col), CultureInfo.InvariantCulture);
                    if (exact != -1 && exact != 1) throw new StageFailure("PRECISION");
                }
                if (size > 4L * 1024 * 1024 || size > 64L * 1024 * 1024 - total) throw new StageFailure("LIMIT");
                total += size; chunkBytes += size; countRows++; rows.Add(row);
                if (rows.Count >= 256 || chunkBytes >= 256 * 1024) {
                    Send("STAGE_CHUNK\t" + run.Id + "\t" + chunks.ToString(CultureInfo.InvariantCulture) + "\t" + Encode(serializer.Serialize(new { columns = names, affinities = affinities, rows = rows })));
                    chunks++; rows.Clear(); chunkBytes = 0;
                }
            }
        }
        if (rows.Count > 0 || chunks == 0) {
            Send("STAGE_CHUNK\t" + run.Id + "\t" + chunks.ToString(CultureInfo.InvariantCulture) + "\t" + Encode(serializer.Serialize(new { columns = names, affinities = affinities, rows = rows })));
            chunks++;
        }
        return serializer.Serialize(new { chunks = chunks, truncated = false });
    }
    static string ReadRows(DbCommand command, Execution run) {
        using (var reader = command.ExecuteReader(CommandBehavior.SequentialAccess)) {
            return ReadRows(command, reader, run);
        }
    }
    static string ReadRows(DbCommand command, DbDataReader reader, Execution run) {
        var columns = new List<string>();
        var rows = new List<object[]>();
        bool truncated = false;
        long size = 0, chunkSize = 0;
        int count = 0, chunks = 0;
        var serializer = new JavaScriptSerializer { MaxJsonLength = 16 * 1024 * 1024 };
            for (int i = 0; i < reader.FieldCount; i++) {
                columns.Add(reader.GetName(i));
            }
            while (reader.Read()) {
                lock (Gate) { if (run.StopRequested) break; }
                if (count >= (run.Streaming ? run.MaxRows : 1000)) { truncated = true; break; }
                long rowStart = size;
                size += (long)reader.FieldCount * 64 + 32;
                if (size > (run.Streaming ? 32L * 1024 * 1024 : 1024 * 1024)) { truncated = true; break; }
                var row = new object[reader.FieldCount];
                for (int i = 0; i < row.Length; i++) {
                    object raw;
                    if (reader.GetFieldType(i) == typeof(decimal)) {
                        var text = ReadNullableDecimal(reader, i);
                        if (text == null) { row[i] = Cell(DBNull.Value); continue; }
                        size += Encoding.UTF8.GetByteCount(text);
                        row[i] = new { t = "decimal", v = text };
                        continue;
                    }
                    else if (reader.IsDBNull(i)) raw = DBNull.Value;
#if SAFESQL_ORACLE_MANAGED
                    else if (WorkerProvider.IsOracle(command.Connection) && (reader.GetProviderSpecificFieldType(i).Name.StartsWith("OracleTimeStamp",StringComparison.Ordinal) || reader.GetProviderSpecificFieldType(i).Name=="OracleDate")) raw=OracleProvider.Date(reader,i);
#endif
                    else if (reader.GetFieldType(i) == typeof(string)) {
                        bool clipped;
                        raw = ReadText(reader, i, out clipped);
                        if (clipped) truncated = true;
                    }
                    else if (reader.GetFieldType(i) == typeof(byte[])) {
                        long length = reader.GetBytes(i, 0, null, 0, 0);
                        if (length < 0) throw new InvalidOperationException("Binary length unavailable");
                        row[i] = new { t = "binary", v = length.ToString(CultureInfo.InvariantCulture) };
                        continue;
                    } else raw = reader.GetValue(i);
                    if (raw is string) size += Encoding.UTF8.GetByteCount((string)raw);
                    row[i] = Cell(raw);
                }
                if (size > (run.Streaming ? 32L * 1024 * 1024 : 1024 * 1024)) { truncated = true; break; }
                rows.Add(row);
                count++;
                chunkSize += size - rowStart;
                if (run.Streaming && (rows.Count >= 256 || chunkSize >= 256 * 1024)) {
                    Send("CHUNK\t" + run.Id + "\t" + chunks.ToString(CultureInfo.InvariantCulture) + "\t" + Encode(serializer.Serialize(new { columns = columns, rows = rows, truncated = false })));
                    chunks++; rows.Clear(); chunkSize = 0;
                }
            }
        if (run.Streaming) {
            if (rows.Count > 0 || chunks == 0) {
                Send("CHUNK\t" + run.Id + "\t" + chunks.ToString(CultureInfo.InvariantCulture) + "\t" + Encode(serializer.Serialize(new { columns = columns, rows = rows, truncated = false })));
                chunks++;
            }
            return serializer.Serialize(new { chunks = chunks, truncated = truncated });
        }
        return serializer.Serialize(new { columns = columns, rows = rows, truncated = truncated });
    }
    static void Execute(Execution run) {
        string value = null;
        string sqlState = null;
        string stageError = null;
        bool success = false;
        try {
#if SAFESQL_WORKER_TEST
            // Diagnostic-only deterministic race: let Rust send STOP before this
            // query finishes, then let RESULT overtake the delayed STOP response.
            if (run.Id == "late-stop-test") System.Threading.Thread.Sleep(150);
#endif
#if SAFESQL_ORACLE_MANAGED
            if (run.OracleRoutine) value = OracleProvider.Routine(run.Command,run.Id,run.MaxRows,Send,()=>{lock(Gate){return run.StopRequested;}},reader=>ReadRows(run.Command,reader,run),action=>{lock(Gate){if(run.StopRequested)throw new OperationCanceledException();action();}});
            else if (run.StageOracle) value = OracleProvider.Stage(run.Command,run.Id,Send,()=>{lock(Gate){return run.StopRequested;}});
            else
#endif
            if (run.StageAccess) value = ReadAccessStage(run.Command, run);
            else if (run.OracleColumns) value = ReadOracleColumns(run.Command);
            else if (run.Rows) value = ReadRows(run.Command, run);
            else if (run.NonQuery) {
                int count = run.Command.ExecuteNonQuery();
                bool internalPlan = WorkerProvider.IsOracle(run.Command.Connection) &&
                    System.Text.RegularExpressions.Regex.IsMatch(run.Command.CommandText,
                        @"\AEXPLAIN PLAN SET STATEMENT_ID = 'VQPLAN_[0-9A-F]{16}' FOR (?:SELECT|WITH)\b",
                        System.Text.RegularExpressions.RegexOptions.IgnoreCase);
                value = internalPlan ? "0" : count < 0 ? "UNKNOWN" : count.ToString(CultureInfo.InvariantCulture);
            }
            else {
                using (var reader = run.Command.ExecuteReader(CommandBehavior.SequentialAccess)) {
                    if (reader.FieldCount == 0 || !reader.Read()) value = "";
                    else {
                        if (reader.GetFieldType(0) == typeof(decimal)) value = ReadNullableDecimal(reader, 0) ?? "";
                        else if (reader.IsDBNull(0)) value = "";
                        else value = Convert.ToString(reader.GetValue(0), CultureInfo.InvariantCulture);
                    }
                }
            }
            success = true;
        } catch (Exception error) {
#if SAFESQL_ORACLE_MANAGED
            if (error is OracleProvider.TransactionChangedException) transactionBroken = true;
#endif
            var stageFailure = error as StageFailure;
            if (run.StageAccess && stageFailure != null) stageError = stageFailure.Code;
#if SAFESQL_WORKER_TEST
            // Diagnostic mode exposes only the exception type, never driver text or values.
            if (Environment.GetEnvironmentVariable("SAFESQL_WORKER_TEST_ERRORS") == "1") Console.Error.WriteLine(error.GetType().Name + (error is NotSupportedException || error is InvalidOperationException ? ": " + error.Message : ""));
#if SAFESQL_ORACLE_MANAGED
            if (Environment.GetEnvironmentVariable("SAFESQL_WORKER_TEST_ERRORS") == "1" && error is Oracle.ManagedDataAccess.Client.OracleException) Console.Error.WriteLine("ORA-" + ((Oracle.ManagedDataAccess.Client.OracleException)error).Number.ToString("D5", CultureInfo.InvariantCulture));
#endif
#endif
            var odbc = error as OdbcException;
            if (odbc != null && odbc.Errors.Count > 0) {
                string candidate = odbc.Errors[0].SQLState;
                if (candidate != null && candidate.Length == 5) {
                    bool valid = true;
                    foreach (char c in candidate) if (!((c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9'))) valid = false;
                    if (valid) sqlState = candidate;
                }
            }
#if SAFESQL_ORACLE_MANAGED
            var oracle = error as Oracle.ManagedDataAccess.Client.OracleException;
            if (oracle != null && oracle.Number > 0 && oracle.Number <= 99999)
                sqlState = "ORA-" + oracle.Number.ToString("D5", CultureInfo.InvariantCulture);
#endif
        }
        Task cancelTask;
        bool stopped;
        lock (Gate) {
            run.QueryFinished = true;
            stopped = run.StopRequested;
            cancelTask = run.CancelTask;
            if (stopped || !success) uncertain = true;
#if SAFESQL_WORKER_TEST
            if (stopped && Environment.GetEnvironmentVariable("SAFESQL_WORKER_TEST_CANCEL_DELAY") == "1") Send("TEST_QUERY\t" + run.Id + "\tFINISHED");
#endif
        }
        // A blocked Cancel must not block the command reader. Keep the command and connection
        // reserved until both ODBC calls have returned; never dispose a handle in use.
        if (cancelTask != null) cancelTask.Wait();
        run.Command.Dispose();
        lock (Gate) {
            active = null;
            Send("RESULT\t" + run.Id + "\t" + (stopped ? "UNKNOWN" : success ? "OK\t" + Encode(value) : stageError != null ? "ERROR_STAGE\t" + stageError : "ERROR_UNKNOWN" + (sqlState == null ? "" : "\t" + sqlState)));
        }
    }
    static void Stop(string id) {
#if SAFESQL_WORKER_TEST
        if (id == "late-stop-test") System.Threading.Thread.Sleep(800);
#endif
        lock (Gate) {
            if (controlActive) { Send("STOP\t" + id + "\tCONTROL_RUNNING"); return; }
            if (active == null || active.Id != id) { Send("STOP\t" + id + "\tNOT_RUNNING"); return; }
            if (active.QueryFinished) { Send("STOP\t" + id + (active.StopRequested ? "\tPENDING" : "\tNOT_RUNNING")); return; }
            if (active.StopRequested) { Send("STOP\t" + id + "\tALREADY_REQUESTED"); return; }
            var run = active;
            run.StopRequested = true;
            if (run.Command == null) {
                Send("STOP\t" + id + "\tREQUESTED");
                Send("CANCEL\t" + id + "\tFAILED");
                return;
            }
            run.CancelTask = Task.Run(() => {
                bool sent = false;
                do {
                  try {
#if SAFESQL_WORKER_TEST
                    // Diagnostic-only hook simulates a Cancel call that does not return promptly.
                    if (Environment.GetEnvironmentVariable("SAFESQL_WORKER_TEST_CANCEL_DELAY") == "1") System.Threading.Thread.Sleep(8000);
                    if (Environment.GetEnvironmentVariable("SAFESQL_WORKER_TEST_CANCEL_FAIL") == "1") throw new InvalidOperationException();
#endif
                    run.Command.Cancel();
                    sent = true;
                  } catch { }
                  if (!run.OracleRoutine) break;
                  lock (Gate) { if (run.QueryFinished) break; }
                  System.Threading.Thread.Sleep(50);
                } while (true);
                if (!sent) { lock (Gate) { Send("CANCEL\t" + run.Id + "\tFAILED"); } }
            });
            Send("STOP\t" + id + "\tREQUESTED");
        }
    }
    static void StartTransactionControl(string command) {
        lock (Gate) {
            if (active != null || controlActive) { Send(command + "\tBUSY"); return; }
            if (connection == null) { Send(command + "\tINVALID_STATE"); return; }
            if (command == "BEGIN" && (transaction != null || uncertain)) { Send("BEGIN\tINVALID_STATE"); return; }
            if (command == "COMMIT" && (transaction == null || uncertain)) { Send("COMMIT\tINVALID_STATE"); return; }
            if (command == "ROLLBACK" && (transaction == null || transactionBroken)) { Send("ROLLBACK\tRECONNECT_REQUIRED"); return; }
            controlActive = true;
            Send(command + "\tSTARTED");
            Task.Run(() => {
                bool success = false;
                try {
#if SAFESQL_WORKER_TEST
                    // Diagnostic-only hook to test responsiveness independently of a DB lock.
                    if (command == "COMMIT" && Environment.GetEnvironmentVariable("SAFESQL_WORKER_TEST_DELAY") == "1") System.Threading.Thread.Sleep(1000);
#endif
                    if (command == "BEGIN") transaction = connection.BeginTransaction();
                    else {
                        if (command == "COMMIT") transaction.Commit();
                        else transaction.Rollback();
                        var finished = transaction;
                        transaction = null;
                        finished.Dispose();
                    }
                    success = true;
                } catch { }
                lock (Gate) {
                    if (!success) uncertain = true;
                    else if (command == "ROLLBACK") uncertain = false;
                    controlActive = false;
                    Send(command + (success ? "\tOK" : "\tERROR_UNKNOWN"));
                }
            });
        }
    }
    static void Control(string command, string arg) {
        if (command == "BEGIN" || command == "COMMIT" || command == "ROLLBACK") { StartTransactionControl(command); return; }
        lock (Gate) {
            if (active != null || controlActive) { Send(command + "\tBUSY"); return; }
            try {
                switch (command) {
                    case "OPEN":
                        if (connection != null) { Send("OPEN\tALREADY_OPEN"); break; }
                        connection = WorkerProvider.CreateConnection(Decode(arg));
                        try { connection.Open(); WorkerProvider.AfterOpen(connection); } catch { connection.Dispose(); connection = null; throw; }
                        uncertain = false; transactionBroken = false; Send("OPEN\tOK"); break;
                    case "CLOSE":
                        if (transaction != null) { Send("CLOSE\tUNCOMMITTED"); break; }
                        if (uncertain) { Send("CLOSE\tSTATE_UNKNOWN"); break; }
                        if (connection != null) { connection.Dispose(); connection = null; }
                        uncertain = false; Send("CLOSE\tOK"); break;
                    case "DISCARD":
                        // Explicit caller decision: closing does not establish the DB outcome.
                        if (transaction != null) { transaction.Dispose(); transaction = null; }
                        if (connection != null) { connection.Dispose(); connection = null; }
                        uncertain = false; transactionBroken = false; Send("DISCARD\tCLOSED_OUTCOME_UNKNOWN"); break;
                    default: Send("ERROR\tUNKNOWN_COMMAND"); break;
                }
            } catch { uncertain = true; Send(command + "\tERROR_UNKNOWN"); }
        }
    }
    public static void Main() {
        WorkerProvider.Bootstrap();
        RunMain();
    }
    [System.Runtime.CompilerServices.MethodImpl(System.Runtime.CompilerServices.MethodImplOptions.NoInlining)]
    static void RunMain() {
        System.Threading.Thread.CurrentThread.CurrentCulture=CultureInfo.InvariantCulture;
        System.Threading.Thread.CurrentThread.CurrentUICulture=CultureInfo.InvariantCulture;
        Console.OutputEncoding = new UTF8Encoding(false);
        string line;
        while ((line = Console.ReadLine()) != null) {
            var parts = line.Split('\t');
            if (parts[0] == "QUIT") {
                lock (Gate) {
                    if (active != null || controlActive) { Send("QUIT\tBUSY"); continue; }
                    if (transaction != null) { Send("QUIT\tUNCOMMITTED"); continue; }
                    if (uncertain) { Send("QUIT\tSTATE_UNKNOWN"); continue; }
                    try {
                        if (connection != null) { connection.Dispose(); connection = null; }
                        Send("CLOSE\tOK");
                    } catch { uncertain = true; Send("QUIT\tERROR_UNKNOWN"); continue; }
                }
                break;
            }
            if (parts[0] == "METADATA" && parts.Length == 3) { StartMetadata(parts[1], parts[2]); continue; }
            if (parts[0] == "STAGE_ORACLE" && parts.Length == 3) {
                try {
                    if(!WorkerProvider.IsOracle(connection))throw new NotSupportedException();
                    var path=new JavaScriptSerializer().Deserialize<string[]>(Decode(parts[2]));
                    if(path.Length<1||path.Length>2)throw new FormatException();
                    var quoted=new List<string>();foreach(string part in path){if(String.IsNullOrEmpty(part)||part.IndexOf('\0')>=0)throw new FormatException();quoted.Add("\""+part.Replace("\"","\"\"")+"\"");}
                    StartQuery(parts[1],"SELECT * FROM "+String.Join(".",quoted.ToArray()),false,false,new string[0],false,false,100000,null,true);
                } catch {Send("EXEC\t"+parts[1]+"\tPARAMETER_REJECTED");}
                continue;
            }
            if (parts[0] == "STAGE_ACCESS" && parts.Length == 3) {
                try { string table = Decode(parts[2]); StartQuery(parts[1], "SELECT * FROM " + StageIdentifier(table), false, false, new string[0], false, false, 100000, table); }
                catch { Send("EXEC\t" + parts[1] + "\tPARAMETER_REJECTED"); }
                continue;
            }
            if ((parts[0] == "EXEC" || parts[0] == "QUERY" || parts[0] == "QUERY2" || parts[0] == "MUTATE" || parts[0] == "CALL2") && parts.Length >= 3) {
                try {
                    bool routine = parts[0] == "CALL2";
                    bool streaming = parts[0] == "QUERY2" || routine;
                    int offset = streaming ? 4 : 3, maxRows = 100000;
                    if (streaming && (parts.Length < 4 || !Int32.TryParse(parts[3], NumberStyles.None, CultureInfo.InvariantCulture, out maxRows) || maxRows < 0 || maxRows > 100000)) throw new FormatException();
                    var parameters = new string[parts.Length - offset];
                    Array.Copy(parts, offset, parameters, 0, parameters.Length);
                    StartQuery(parts[1], Decode(parts[2]), parts[0] == "QUERY" || (streaming && !routine), parts[0] == "MUTATE", parameters, false, streaming, maxRows, null, false, routine);
                } catch { Send("EXEC\t" + parts[1] + "\tPARAMETER_REJECTED"); }
            }
            else if (parts[0] == "STOP" && parts.Length == 2) Stop(parts[1]);
            else Control(parts[0], parts.Length > 1 ? parts[1] : "");
        }
    }
}
