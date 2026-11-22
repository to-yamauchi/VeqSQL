using System;
using System.Data.Odbc;
using System.Diagnostics;
using System.Threading;
using System.Threading.Tasks;

// Dedicated test file only. Cancel does not imply a confirmed cancellation.
public static class AccessTxCancelProbe {
    static long Scalar(OdbcConnection connection, OdbcTransaction transaction, string sql) {
        using (var command = connection.CreateCommand()) {
            command.Transaction = transaction;
            command.CommandText = sql;
            return Convert.ToInt64(command.ExecuteScalar());
        }
    }
    public static string Run(string path, bool requestCancel) {
        using (var connection = new OdbcConnection("Driver={Microsoft Access Driver (*.mdb, *.accdb)};DBQ=" + path + ";")) {
            connection.Open();
            using (var transaction = connection.BeginTransaction()) {
                using (var update = connection.CreateCommand()) {
                    update.Transaction = transaction;
                    update.CommandText = "UPDATE items SET id=100 WHERE id=0";
                    if (update.ExecuteNonQuery() != 1) return "inconclusive:update_count";
                }
                using (var command = connection.CreateCommand()) {
                    command.Transaction = transaction;
                    command.CommandTimeout = 0;
                    command.CommandText = "SELECT COUNT(*) FROM items AS a, items AS b, items AS c, items AS d, items AS e";
                    var started = new ManualResetEventSlim();
                    var timer = Stopwatch.StartNew();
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
                    if (!query.Wait(20000)) return "query_pending;cancel=" + (cancel.IsCompleted ? cancel.Result : "pending");
                    var elapsed = timer.ElapsedMilliseconds;
                    if (!cancel.Wait(3000)) return "cancel_pending;query=" + query.Result;
                    try {
                        var before = Scalar(connection, transaction, "SELECT COUNT(*) FROM items WHERE id=100");
                        transaction.Rollback();
                        var after = Scalar(connection, null, "SELECT COUNT(*) FROM items WHERE id=0");
                        return "cancel=" + cancel.Result + ";query=" + query.Result + ";elapsed_ms=" + elapsed + ";updated_before_rollback=" + before + ";restored_after_rollback=" + after;
                    } catch (Exception e) { return "cancel=" + cancel.Result + ";query=" + query.Result + ";recovery_error=" + e.GetType().Name; }
                }
            }
        }
    }
}
