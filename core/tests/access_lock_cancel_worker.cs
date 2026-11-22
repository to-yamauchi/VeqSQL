using System;
using System.Data.Odbc;
using System.Diagnostics;
using System.Threading;
using System.Threading.Tasks;

// 専用ファイルでのみ使用する診断。Cancelの戻りとSQL自体の結果を分けて報告する。
public static class AccessLockCancelProbe {
    public static string Run(string path, bool requestCancel) {
        var cs = "Driver={Microsoft Access Driver (*.mdb, *.accdb)};DBQ=" + path + ";";
        using (var owner = new OdbcConnection(cs))
        using (var contender = new OdbcConnection(cs)) {
            owner.Open();
            contender.Open();
            using (var tx = owner.BeginTransaction())
            using (var first = owner.CreateCommand())
            using (var second = contender.CreateCommand()) {
                first.Transaction = tx;
                first.CommandText = "UPDATE items SET value_col=2 WHERE id=1";
                if (first.ExecuteNonQuery() != 1) return "inconclusive:owner_did_not_lock_row";
                second.CommandTimeout = 0;
                second.CommandText = "UPDATE items SET value_col=3 WHERE id=1";
                var started = new ManualResetEventSlim();
                var timer = Stopwatch.StartNew();
                var query = Task.Run(() => {
                    started.Set();
                    try { return "success:" + second.ExecuteNonQuery(); }
                    catch (OdbcException error) { return "odbc_error:" + (error.Errors.Count > 0 ? error.Errors[0].SQLState : "unknown"); }
                    catch (Exception error) { return "error:" + error.GetType().Name; }
                });
                started.Wait();
                Thread.Sleep(300);
                if (query.IsCompleted) { tx.Rollback(); return "inconclusive:finished_before_cancel:" + query.Result; }
                var cancel = requestCancel ? Task.Run(() => {
                    try { second.Cancel(); return "returned"; }
                    catch (Exception error) { return "error:" + error.GetType().Name; }
                }) : Task.FromResult("not_sent");
                Thread.Sleep(1700);
                tx.Rollback();
                if (!cancel.Wait(3000)) return "cancel_pending_after_unlock";
                if (!query.Wait(5000)) return "query_pending_after_unlock;cancel=" + cancel.Result;
                string outcome = query.Result;
                try {
                    using (var next = contender.CreateCommand()) {
                        next.CommandText = "SELECT value_col FROM items WHERE id=1";
                        var value = Convert.ToInt32(next.ExecuteScalar());
                        return "cancel=" + cancel.Result + ";query=" + outcome + ";value=" + value + ";elapsed_ms=" + timer.ElapsedMilliseconds;
                    }
                } catch (Exception error) { return "cancel=" + cancel.Result + ";query=" + outcome + ";reuse_error=" + error.GetType().Name; }
            }
        }
    }
}
