# Diagnostic: dedicated Access file and isolated worker process only.
param([switch]$Transactional)
$ErrorActionPreference = 'Stop'
$root = Join-Path $env:TEMP ('safesql-worker-lock-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $root | Out-Null
$path = Join-Path $root 'probe.accdb'; $exe = Join-Path $root 'worker.exe'
$catalog = $null; $ado = $null; $owner = $null; $tx = $null; $worker = $null
function Encode-Value([string]$value) { [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($value)) }
function Send-Worker([string]$line) { $worker.StandardInput.WriteLine($line); $worker.StandardInput.Flush() }
function Read-Worker {
    $read = $worker.StandardOutput.ReadLineAsync()
    if (-not $read.Wait(20000)) { throw 'worker response timeout' }
    return $read.Result
}
function Expect-Worker([string]$expected) { $line = Read-Worker; if ($line -cne $expected) { throw "unexpected response: $line" } }
try {
    $compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
    & $compiler /nologo /define:SAFESQL_WORKER_TEST /r:System.Data.dll /r:System.Web.Extensions.dll "/out:$exe" (Join-Path $PSScriptRoot '..\..\src-tauri\worker\SafeSqlOdbcWorker.cs')
    if ($LASTEXITCODE -ne 0) { throw 'worker compilation failed' }
    $catalog = New-Object -ComObject ADOX.Catalog
    $catalog.Create("Provider=Microsoft.ACE.OLEDB.12.0;Data Source=$path;") | Out-Null
    $ado = $catalog.ActiveConnection
    $ado.Execute('CREATE TABLE items (id LONG, value_col LONG)') | Out-Null
    $ado.Execute('INSERT INTO items VALUES (1, 1)') | Out-Null
    $ado.Close(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($ado); $ado = $null
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($catalog); $catalog = $null
    $connstr = "Driver={Microsoft Access Driver (*.mdb, *.accdb)};DBQ=$path;"
    $owner = New-Object System.Data.Odbc.OdbcConnection($connstr); $owner.Open()
    $start = New-Object System.Diagnostics.ProcessStartInfo
    $start.FileName = $exe; $start.UseShellExecute = $false; $start.CreateNoWindow = $true
    $start.RedirectStandardInput = $true; $start.RedirectStandardOutput = $true; $start.RedirectStandardError = $true
    $worker = [System.Diagnostics.Process]::Start($start)
    foreach ($mode in @('cancel', 'baseline')) {
        Send-Worker ("OPEN`t" + (Encode-Value $connstr)); Expect-Worker "OPEN`tOK"
        if ($Transactional) { Send-Worker 'BEGIN'; Expect-Worker "BEGIN`tSTARTED"; Expect-Worker "BEGIN`tOK" }
        $tx = $owner.BeginTransaction()
        $hold = $owner.CreateCommand(); $hold.Transaction = $tx; $hold.CommandText = 'UPDATE items SET value_col=2 WHERE id=1'
        if ($hold.ExecuteNonQuery() -ne 1) { throw 'owner did not lock target row' }; $hold.Dispose()
        Send-Worker ("MUTATE`t$mode`t" + (Encode-Value 'UPDATE items SET value_col=3 WHERE id=1'))
        Expect-Worker "EXEC`t$mode`tSTARTED"
        Start-Sleep -Milliseconds 200
        if ($mode -eq 'cancel') { Send-Worker "STOP`t$mode"; Expect-Worker "STOP`t$mode`tREQUESTED" }
        $pending = $worker.StandardOutput.ReadLineAsync()
        $early = $pending.Wait(1200)
        $tx.Rollback(); $tx.Dispose(); $tx = $null
        if (-not $early -and -not $pending.Wait(10000)) { throw 'worker did not complete after unlock' }
        $result = $pending.Result
        if ($mode -eq 'cancel' -and $result -cne "RESULT`tcancel`tUNKNOWN") { throw "unexpected cancellation result: $result" }
        if ($mode -eq 'baseline' -and $result -notmatch '^RESULT\tbaseline\t(OK\t|ERROR_UNKNOWN)') { throw "unexpected baseline result: $result" }
        $check = $owner.CreateCommand(); $check.CommandText = 'SELECT value_col FROM items WHERE id=1'
        $value = [int]$check.ExecuteScalar(); $check.Dispose()
        $workerValue = 'not_checked'
        if ($mode -eq 'baseline' -and $result -match '^RESULT\tbaseline\tOK\t') {
            Send-Worker ("EXEC`tvisible`t" + (Encode-Value 'SELECT value_col FROM items WHERE id=1'))
            Expect-Worker "EXEC`tvisible`tSTARTED"
            $visible = (Read-Worker).Split("`t")
            if ($visible.Length -ne 4 -or $visible[2] -ne 'OK') { throw 'worker value query failed' }
            $workerValue = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($visible[3]))
        }
        $observer = New-Object System.Data.Odbc.OdbcConnection($connstr)
        try {
            $observer.Open(); $observe = $observer.CreateCommand(); $observe.CommandText = 'SELECT value_col FROM items WHERE id=1'
            $freshValue = [int]$observe.ExecuteScalar(); $observe.Dispose()
        } finally { $observer.Dispose() }
        if ($Transactional) {
            $finish = if ($mode -eq 'cancel') { 'ROLLBACK' } else { 'COMMIT' }
            Send-Worker $finish; Expect-Worker "$finish`tSTARTED"; Expect-Worker "$finish`tOK"
        }
        Send-Worker 'DISCARD'; Expect-Worker "DISCARD`tCLOSED_OUTCOME_UNKNOWN"
        $observer = New-Object System.Data.Odbc.OdbcConnection($connstr)
        try {
            $observer.Open(); $observe = $observer.CreateCommand(); $observe.CommandText = 'SELECT value_col FROM items WHERE id=1'
            $closedValue = [int]$observe.ExecuteScalar(); $observe.Dispose()
        } finally { $observer.Dispose() }
        if ($Transactional -and $mode -eq 'cancel' -and $closedValue -ne 1) { throw 'rollback did not restore value' }
        if ($Transactional -and $mode -eq 'baseline' -and $closedValue -ne 3) { throw 'commit did not persist value' }
        Write-Output ("transactional=$Transactional;mode=$mode;finished_before_unlock=$early;result=$result;worker_value=$workerValue;owner_value=$value;fresh_connection_value=$freshValue;after_close_value=$closedValue")
        Send-Worker ("OPEN`t" + (Encode-Value $connstr)); Expect-Worker "OPEN`tOK"
        Send-Worker ("EXEC`treuse`t" + (Encode-Value 'SELECT COUNT(*) FROM items'))
        Expect-Worker "EXEC`treuse`tSTARTED"; Expect-Worker ("RESULT`treuse`tOK`t" + (Encode-Value '1'))
        Send-Worker 'CLOSE'; Expect-Worker "CLOSE`tOK"
        $reset = $owner.CreateCommand(); $reset.CommandText = 'UPDATE items SET value_col=1 WHERE id=1'; [void]$reset.ExecuteNonQuery(); $reset.Dispose()
    }
    Send-Worker 'QUIT'; Expect-Worker "CLOSE`tOK"
    if (-not $worker.WaitForExit(5000)) { throw 'worker did not exit' }
} finally {
    if ($null -ne $tx) { try { $tx.Rollback() } catch {}; $tx.Dispose() }
    if ($null -ne $worker) { if (-not $worker.HasExited) { $worker.Kill(); $worker.WaitForExit() }; $worker.Dispose() }
    if ($null -ne $owner) { $owner.Dispose() }
    if ($null -ne $ado) { if ($ado.State -ne 0) { $ado.Close() }; [void][Runtime.InteropServices.Marshal]::ReleaseComObject($ado) }
    if ($null -ne $catalog) { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($catalog) }
    foreach ($item in @($path, $exe)) { if (Test-Path -LiteralPath $item) { Remove-Item -LiteralPath $item } }
    if (Test-Path -LiteralPath $root) {
        if ((Get-ChildItem -LiteralPath $root -Force | Measure-Object).Count -eq 0) { Remove-Item -LiteralPath $root }
        else { Write-Output ("cleanup_pending: " + $root) }
    }
}
