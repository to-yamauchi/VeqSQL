# Dedicated temporary Access file only; never use an existing database.
param([switch]$Transactional, [switch]$TauriBoundary, [switch]$ReleaseWorker, [switch]$RequireTauriForce, [int]$BeforeStopMs = 1200)
$ErrorActionPreference = 'Stop'
$root = Join-Path $env:TEMP ('safesql-worker-force-lock-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $root | Out-Null
$path = Join-Path $root 'probe.accdb'
$exe = Join-Path $root 'worker.exe'
$catalog = $null; $ado = $null; $owner = $null; $transaction = $null; $worker = $null
function Encode-Value([string]$value) { [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($value)) }
function Send-Worker([string]$line) { $worker.StandardInput.WriteLine($line); $worker.StandardInput.Flush() }
function Expect-Worker([string]$expected) {
    $read = $worker.StandardOutput.ReadLineAsync()
    if (-not $read.Wait(20000)) { throw 'worker response timeout' }
    if ($read.Result -cne $expected) { throw 'unexpected worker response' }
}
try {
    if ($ReleaseWorker) {
        & (Join-Path $PSScriptRoot '..\..\src-tauri\worker\build-worker.ps1') -OutputPath $exe
    } else {
        $compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
        & $compiler /nologo /define:SAFESQL_WORKER_TEST /r:System.Data.dll /r:System.Web.Extensions.dll "/out:$exe" (Join-Path $PSScriptRoot '..\..\src-tauri\worker\SafeSqlOdbcWorker.cs')
        if ($LASTEXITCODE -ne 0) { throw 'worker compilation failed' }
    }
    $catalog = New-Object -ComObject ADOX.Catalog
    $catalog.Create("Provider=Microsoft.ACE.OLEDB.12.0;Data Source=$path;") | Out-Null
    $ado = $catalog.ActiveConnection
    $ado.Execute('CREATE TABLE items (id LONG, value_col LONG)') | Out-Null
    $ado.Execute('INSERT INTO items VALUES (1, 1)') | Out-Null
    $ado.Close(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($ado); $ado = $null
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($catalog); $catalog = $null
    $connectionString = "Driver={Microsoft Access Driver (*.mdb, *.accdb)};DBQ=$path;"
    $owner = New-Object System.Data.Odbc.OdbcConnection($connectionString); $owner.Open()
    $start = New-Object System.Diagnostics.ProcessStartInfo
    $start.FileName = $exe; $start.UseShellExecute = $false; $start.CreateNoWindow = $true
    $start.RedirectStandardInput = $true; $start.RedirectStandardOutput = $true; $start.RedirectStandardError = $true
    $worker = [System.Diagnostics.Process]::Start($start)
    Send-Worker ("OPEN`t" + (Encode-Value $connectionString)); Expect-Worker "OPEN`tOK"
    if ($Transactional) { Send-Worker 'BEGIN'; Expect-Worker "BEGIN`tSTARTED"; Expect-Worker "BEGIN`tOK" }
    $transaction = $owner.BeginTransaction()
    $hold = $owner.CreateCommand(); $hold.Transaction = $transaction; $hold.CommandText = 'UPDATE items SET value_col=2 WHERE id=1'
    if ($hold.ExecuteNonQuery() -ne 1) { throw 'owner did not lock target row' }; $hold.Dispose()
    Send-Worker ("MUTATE`tlocked`t" + (Encode-Value 'UPDATE items SET value_col=3 WHERE id=1'))
    Expect-Worker "EXEC`tlocked`tSTARTED"
    Start-Sleep -Milliseconds 200
    Send-Worker "STOP`tlocked"; Expect-Worker "STOP`tlocked`tREQUESTED"
    $pending = $worker.StandardOutput.ReadLineAsync()
    $early = $pending.Wait(1200)
    if ($early) { throw 'worker completed before termination; lock scenario not established' }
    $worker.Kill()
    if (-not $worker.WaitForExit(10000)) { throw 'worker did not exit after termination' }
    $transaction.Rollback(); $transaction.Dispose(); $transaction = $null
    # Repeat the lock with the Rust session coordinator, not only the raw worker.
    $transaction = $owner.BeginTransaction()
    $hold = $owner.CreateCommand(); $hold.Transaction = $transaction; $hold.CommandText = 'UPDATE items SET value_col=2 WHERE id=1'
    if ($hold.ExecuteNonQuery() -ne 1) { throw 'owner did not relock target row' }; $hold.Dispose()
    $env:SAFESQL_TEST_ODBC_WORKER = $exe
    $env:SAFESQL_TEST_ACCESS_PATH = $path
    $env:SAFESQL_TEST_TRANSACTIONAL = if ($Transactional) { '1' } else { '0' }
    $env:SAFESQL_TEST_BEFORE_STOP_MS = [string]$BeforeStopMs
    $env:SAFESQL_TEST_REQUIRE_TAURI_FORCE = if ($RequireTauriForce) { '1' } else { '0' }
    & cargo test -p safesql-core --features odbc-worker-experimental --offline --test odbc_worker_lock_bridge -- --ignored --test-threads=1
    if ($LASTEXITCODE -ne 0) { throw 'Rust lock bridge test failed' }
    if ($TauriBoundary) {
        $features = if ($ReleaseWorker) { 'packaged-odbc-worker' } else { 'experimental-odbc-worker' }
        & cargo test --manifest-path src-tauri/Cargo.toml --features $features --locked --offline experimental_access_lock_force_tauri -- --ignored --test-threads=1 --nocapture
        if ($LASTEXITCODE -ne 0) { throw 'Tauri lock boundary test failed' }
    }
    $transaction.Rollback(); $transaction.Dispose(); $transaction = $null
    $observer = New-Object System.Data.Odbc.OdbcConnection($connectionString)
    try {
        $observer.Open(); $command = $observer.CreateCommand(); $command.CommandText = 'SELECT value_col FROM items WHERE id=1'
        $observed = [int]$command.ExecuteScalar(); $command.Dispose()
    } finally { $observer.Dispose() }
    if ($observed -ne 1) { throw 'unexpected value after owner rollback' }
    Write-Output ("release_worker=$ReleaseWorker; transactional=$Transactional; finished_before_termination=$early; worker_exited=True; observed_after_unlock=$observed; operation_outcome=unknown")
} finally {
    Remove-Item Env:SAFESQL_TEST_ODBC_WORKER -ErrorAction SilentlyContinue
    Remove-Item Env:SAFESQL_TEST_ACCESS_PATH -ErrorAction SilentlyContinue
    Remove-Item Env:SAFESQL_TEST_TRANSACTIONAL -ErrorAction SilentlyContinue
    Remove-Item Env:SAFESQL_TEST_BEFORE_STOP_MS -ErrorAction SilentlyContinue
    Remove-Item Env:SAFESQL_TEST_REQUIRE_TAURI_FORCE -ErrorAction SilentlyContinue
    if ($null -ne $transaction) { try { $transaction.Rollback() } catch {}; $transaction.Dispose() }
    if ($null -ne $worker) { if (-not $worker.HasExited) { $worker.Kill(); $worker.WaitForExit() }; $worker.Dispose() }
    if ($null -ne $owner) { $owner.Dispose() }
    if ($null -ne $ado) { if ($ado.State -ne 0) { $ado.Close() }; [void][Runtime.InteropServices.Marshal]::ReleaseComObject($ado) }
    if ($null -ne $catalog) { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($catalog) }
    foreach ($item in @($path, $exe)) {
        for ($attempt = 0; $attempt -lt 20 -and (Test-Path -LiteralPath $item); $attempt++) {
            try { Remove-Item -LiteralPath $item -ErrorAction Stop } catch { Start-Sleep -Milliseconds 100 }
        }
    }
    if (Test-Path -LiteralPath $root) {
        if ((Get-ChildItem -LiteralPath $root -Force | Measure-Object).Count -eq 0) { Remove-Item -LiteralPath $root }
        else { Write-Output ("cleanup_pending: " + $root) }
    }
}
