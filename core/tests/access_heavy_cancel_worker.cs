using System;
using System.Data.Odbc;
using System.Diagnostics;
using System.Threading;
using System.Threading.Tasks;

// Dedicated Access file only. Diagnostic for a potential ODBC worker process.
public static class AccessHeavyCancelProbe {
    public static string Run(string path, bool requestCancel) {
        using (var connection = new OdbcConnection("Driver={Microsoft Access Driver (*.mdb, *.accdb)};DBQ=" + path + ";")) {
            connection.Open();
            using (var command = connection.CreateCommand()) {
                command.CommandTimeout = 0;
                command.CommandText = "SELECT COUNT(*) FROM items AS a, items AS b, items AS c, items AS d, items AS e";
                var timer = Stopwatch.StartNew();
                var started = new ManualResetEventSlim();
                var query = Task.Run(() => {
                    started.Set();
                    try { return "success:" + Convert.ToInt64(command.ExecuteScalar()); }
                    catch (OdbcException e) { return "odbc_error:" + (e.Errors.Count > 0 ? e.Errors[0].SQLState : "unknown"); }
                    catch (Exception e) { return "error:" + e.GetType().Name; }
                });
                started.Wait();
                Thread.Sleep(300);
                if (query.IsCompleted) return "inconclusive:finished_before_request;query=" + query.Result;
                var cancel = requestCancel ? Task.Run(() => {
                    try { command.Cancel(); return "returned"; }
                    catch (Exception e) { return "error:" + e.GetType().Name; }
                }) : Task.FromResult("not_sent");
                if (!query.Wait(20000)) return "query_pending;elapsed_ms=" + timer.ElapsedMilliseconds + ";cancel=" + (cancel.IsCompleted ? cancel.Result : "pending");
                var elapsed = timer.ElapsedMilliseconds;
                if (!cancel.Wait(3000)) return "cancel_pending;query=" + query.Result + ";elapsed_ms=" + elapsed;
                try {
                    using (var next = connection.CreateCommand()) {
                        next.CommandText = "SELECT COUNT(*) FROM items";
                        return "cancel=" + cancel.Result + ";query=" + query.Result + ";elapsed_ms=" + elapsed + ";next=" + Convert.ToInt32(next.ExecuteScalar());
                    }
                } catch (Exception e) { return "cancel=" + cancel.Result + ";query=" + query.Result + ";elapsed_ms=" + elapsed + ";reuse_error=" + e.GetType().Name; }
            }
        }
    }
}
