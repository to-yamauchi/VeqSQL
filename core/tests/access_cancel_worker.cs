using System;
using System.Data.Odbc;
using System.Diagnostics;
using System.Threading;
using System.Threading.Tasks;

public static class AccessCancelProbe {
    public static string Run(string path) {
        var connection = new OdbcConnection("Driver={Microsoft Access Driver (*.mdb, *.accdb)};DBQ=" + path + ";");
        connection.Open();
        var command = connection.CreateCommand();
        command.CommandText = "SELECT COUNT(*) FROM [items] AS a, [items] AS b, [items] AS c, [items] AS d, [items] AS e";
        command.CommandTimeout = 0;
        var started = new ManualResetEventSlim();
        var timer = Stopwatch.StartNew();
        var query = Task.Run(() => {
            started.Set();
            try { command.ExecuteScalar(); return "completed"; }
            catch (OdbcException error) { return "odbc_error:" + (error.Errors.Count > 0 ? error.Errors[0].SQLState : "unknown"); }
            catch (Exception error) { return "error:" + error.GetType().Name; }
        });
        started.Wait();
        Thread.Sleep(300);
        if (query.IsCompleted) return "inconclusive:query_finished_before_request:" + query.Result;
        var cancel = Task.Run(() => { command.Cancel(); });
        if (!cancel.Wait(3000)) return "cancel_call_pending";
        if (!query.Wait(5000)) return "cancel_returned_but_query_pending";
        var outcome = query.Result;
        try {
            using (var next = connection.CreateCommand()) {
                next.CommandText = "SELECT COUNT(*) FROM [items]";
                var count = Convert.ToInt32(next.ExecuteScalar());
                connection.Close();
                return "outcome=" + outcome + "; elapsed_ms=" + timer.ElapsedMilliseconds + "; next_count=" + count;
            }
        } catch (Exception error) { return "outcome=" + outcome + "; next_error=" + error.GetType().Name; }
    }
}
