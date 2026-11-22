// Test-only worker: if not terminated, creates a marker after stalling during OPEN.
using System;
using System.Diagnostics;
using System.IO;
using System.Threading;

public static class HangOpen {
    public static void Main() {
        string exe = Process.GetCurrentProcess().MainModule.FileName;
        if (Path.GetFileName(exe).StartsWith("after", StringComparison.OrdinalIgnoreCase))
            Console.ReadLine();
        Thread.Sleep(1500);
        File.WriteAllText(exe + ".marker", "still running");
    }
}
