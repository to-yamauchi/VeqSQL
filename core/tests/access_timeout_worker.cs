using System;
using System.Data.Odbc;
using System.Diagnostics;

public static class AccessTimeoutProbe {
    public static string Run(string path, int timeout) {
        using (var connection = new OdbcConnection("Driver={Microsoft Access Driver (*.mdb, *.accdb)};DBQ=" + path + ";")) {
            connection.Open();
            using (var command = connection.CreateCommand()) {
                command.CommandTimeout = timeout;
                command.CommandText = "SELECT COUNT(*) FROM items AS a, items AS b, items AS c, items AS d, items AS e";
                var timer = Stopwatch.StartNew();
                string outcome;
                try { outcome = "success:" + Convert.ToInt64(command.ExecuteScalar()); }
                catch (OdbcException error) { outcome = "odbc_error:" + (error.Errors.Count > 0 ? error.Errors[0].SQLState : "unknown"); }
                catch (Exception error) { outcome = "error:" + error.GetType().Name; }
                var elapsed = timer.ElapsedMilliseconds;
                try {
                    using (var next = connection.CreateCommand()) {
                        next.CommandText = "SELECT COUNT(*) FROM items";
                        return "query=" + outcome + ";elapsed_ms=" + elapsed + ";next=" + Convert.ToInt32(next.ExecuteScalar());
                    }
                } catch (Exception error) { return "query=" + outcome + ";elapsed_ms=" + elapsed + ";reuse_error=" + error.GetType().Name; }
            }
        }
    }
}
