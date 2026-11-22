# Diagnostic: use a dedicated Access file and isolated worker process.
param([switch]$DelayCancel, [switch]$FailCancel, [switch]$TauriBoundary, [string]$TestFilter = '')
$ErrorActionPreference = 'Stop'
$root = Join-Path $env:TEMP ('safesql-worker-prototype-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $root | Out-Null
$database = Join-Path $root 'probe.accdb'
$exe = Join-Path $root 'worker.exe'
$hangBefore = Join-Path $root 'before.exe'
$hangAfter = Join-Path $root 'after.exe'
$catalog = $null; $connection = $null; $worker = $null
function Encode-Value([string]$value) { [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($value)) }
function Send-Worker([string]$line) { $worker.StandardInput.WriteLine($line); $worker.StandardInput.Flush() }
function Expect-Worker([string]$expected) {
    $pending = $worker.StandardOutput.ReadLineAsync()
    if (-not $pending.Wait(30000)) { throw 'worker response timeout' }
    $actual = $pending.Result
    if ($actual -cne $expected) { throw "unexpected response: $actual" }
}
try {
    $compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
    & $compiler /nologo /define:SAFESQL_WORKER_TEST /r:System.Data.dll /r:System.Web.Extensions.dll "/out:$exe" (Join-Path $PSScriptRoot '..\..\src-tauri\worker\SafeSqlOdbcWorker.cs')
    if ($LASTEXITCODE -ne 0) { throw 'worker compilation failed' }
    & $compiler /nologo "/out:$hangBefore" (Join-Path $PSScriptRoot 'odbc_worker_hang_open.cs')
    if ($LASTEXITCODE -ne 0) { throw 'hang worker compilation failed' }
    Copy-Item -LiteralPath $hangBefore -Destination $hangAfter
    $catalog = New-Object -ComObject ADOX.Catalog
    $catalog.Create("Provider=Microsoft.ACE.OLEDB.12.0;Data Source=$database;") | Out-Null
    $connection = $catalog.ActiveConnection
    $connection.Execute('CREATE TABLE items (id LONG)') | Out-Null
    $connection.Execute('CREATE VIEW worker_sample_view AS SELECT id FROM items') | Out-Null
    for ($i = 0; $i -lt 35; $i++) { $connection.Execute("INSERT INTO items VALUES ($i)") | Out-Null }
    $connection.Execute('CREATE TABLE stage_many (id LONG)') | Out-Null
    $connection.Execute('INSERT INTO stage_many SELECT a.id FROM items AS a, items AS b, items AS c') | Out-Null
    $connection.Execute('CREATE TABLE sample_values (id LONG, label TEXT(40), amount DECIMAL(28,4))') | Out-Null
    $connection.Execute('CREATE TABLE worker_keys (a LONG, b LONG, CONSTRAINT worker_pk PRIMARY KEY (b, a))') | Out-Null
    $connection.Execute('CREATE INDEX worker_same ON worker_keys (a)') | Out-Null
    $connection.Execute('CREATE INDEX worker_same ON sample_values (id)') | Out-Null
    $connection.Execute('CREATE TABLE long_values (payload MEMO, data LONGBINARY)') | Out-Null
    $connection.Execute('CREATE TABLE stage_values (id LONG, flag YESNO, stamp DATETIME, payload MEMO, data LONGBINARY)') | Out-Null
    $connection.Execute('CREATE TABLE stage_fraction (id LONG, stamp DATETIME)') | Out-Null
    $connection.Execute('INSERT INTO stage_fraction VALUES (1,#2026-11-20 12:34:56#)') | Out-Null
    $connection.Execute('INSERT INTO stage_fraction VALUES (2,CDate(46346.52426068287))') | Out-Null
    $connection.Execute('CREATE TABLE stage_decimal (amount DECIMAL(28,4))') | Out-Null
    $jp = [string]::Concat([char]0x65E5, [char]0x672C, [char]0x8A9E)
    $connection.Execute("INSERT INTO sample_values VALUES (1, '$jp', 12345678901234567890.1234)") | Out-Null
    $connection.Execute('INSERT INTO sample_values VALUES (2, NULL, 0.1250)') | Out-Null
    $connection.Execute("INSERT INTO sample_values VALUES (3, 'other', NULL)") | Out-Null
    $connection.Close()
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($connection); $connection = $null
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($catalog); $catalog = $null
    $start = New-Object System.Diagnostics.ProcessStartInfo
    $start.FileName = $exe; $start.UseShellExecute = $false; $start.CreateNoWindow = $true
    $start.RedirectStandardInput = $true; $start.RedirectStandardOutput = $true; $start.RedirectStandardError = $true
    $start.EnvironmentVariables['SAFESQL_WORKER_TEST_DELAY'] = '1'
    $start.EnvironmentVariables['SAFESQL_WORKER_TEST_ERRORS'] = '1'
    if ($DelayCancel) { $start.EnvironmentVariables['SAFESQL_WORKER_TEST_CANCEL_DELAY'] = '1' }
    if ($FailCancel) { $start.EnvironmentVariables['SAFESQL_WORKER_TEST_CANCEL_FAIL'] = '1' }
    $worker = [System.Diagnostics.Process]::Start($start)
    Send-Worker ("OPEN`t" + (Encode-Value "Driver={Microsoft Access Driver (*.mdb, *.accdb)};DBQ=$database;"))
    Expect-Worker "OPEN`tOK"
    $longText = [string]::new([char]0x3042, 100001)
    $binary = [byte[]]::new(12345)
    Send-Worker ("MUTATE`tlong-insert`t" + (Encode-Value 'INSERT INTO long_values (payload, data) VALUES (?, ?)') + "`tS:" + (Encode-Value $longText) + "`tB:" + [Convert]::ToBase64String($binary))
    Expect-Worker "EXEC`tlong-insert`tSTARTED"; Expect-Worker ("RESULT`tlong-insert`tOK`t" + (Encode-Value '1'))
    Send-Worker ("MUTATE`tstage-insert`t" + (Encode-Value 'INSERT INTO stage_values (id,flag,stamp,payload,data) VALUES (1,TRUE,#2026-01-02 03:04:05#,?,?)') + "`tS:" + (Encode-Value $longText) + "`tB:" + [Convert]::ToBase64String($binary))
    Expect-Worker "EXEC`tstage-insert`tSTARTED"; Expect-Worker ("RESULT`tstage-insert`tOK`t" + (Encode-Value '1'))
    Send-Worker ("QUERY`tlong-read`t" + (Encode-Value 'SELECT payload, data FROM long_values'))
    Expect-Worker "EXEC`tlong-read`tSTARTED"
    $read = $worker.StandardOutput.ReadLineAsync()
    if (-not $read.Wait(30000)) { throw 'long query timeout' }
    $parts = $read.Result.Split("`t")
    if ($parts.Length -ne 4 -or $parts[2] -ne 'OK') { throw 'long query failed' }
    $longResult = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($parts[3])) | ConvertFrom-Json
    $marker = [string]::Concat([char]0x2026, '(', [char]0x5207, [char]0x308A, [char]0x8A70, [char]0x3081, ')')
    if ($longResult.rows[0][0].v.Length -ne 100000 + $marker.Length -or -not $longResult.rows[0][0].v.EndsWith($marker)) { throw 'long text clipping differs' }
    if (-not $longResult.truncated) { throw 'clipped text must mark result incomplete' }
    if ($longResult.rows[0][1].t -ne 'binary' -or $longResult.rows[0][1].v -ne '12345') { throw 'binary length differs' }
    $sql = 'SELECT id, label, amount FROM sample_values WHERE id > ? AND (label = ? OR label IS NULL) ORDER BY id'
    Send-Worker ("QUERY`trows`t" + (Encode-Value $sql) + "`tI:" + (Encode-Value '0') + "`tS:" + (Encode-Value $jp))
    Expect-Worker "EXEC`trows`tSTARTED"
    $read = $worker.StandardOutput.ReadLineAsync()
    if (-not $read.Wait(30000)) { throw 'query response timeout' }
    $parts = $read.Result.Split("`t")
    if ($parts.Length -ne 4 -or $parts[0] -ne 'RESULT' -or $parts[1] -ne 'rows' -or $parts[2] -ne 'OK') {
        $diag = $worker.StandardError.ReadLineAsync(); if ($diag.Wait(1000)) { Write-Output ("worker_error_type: " + $diag.Result) }
        throw 'query did not return rows'
    }
    $result = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($parts[3])) | ConvertFrom-Json
    if ($result.rows.Count -ne 2 -or $result.truncated) { throw 'unexpected row count' }
    if ($result.rows[0][0].v -ne '1' -or $result.rows[0][1].v -cne $jp -or $result.rows[0][2].t -ne 'decimal' -or $result.rows[0][2].v -ne '12345678901234567890.1234') { throw 'first row values differ' }
    if ($result.rows[1][1].t -ne 'null' -or $result.rows[1][2].v -ne '0.1250') { throw 'null or decimal differs' }
    Send-Worker ("QUERY`tnull-decimal`t" + (Encode-Value 'SELECT amount FROM sample_values WHERE id=3'))
    Expect-Worker "EXEC`tnull-decimal`tSTARTED"
    $read = $worker.StandardOutput.ReadLineAsync()
    if (-not $read.Wait(30000)) { throw 'null decimal timeout' }
    $parts = $read.Result.Split("`t")
    if ($parts.Length -ne 4 -or $parts[2] -ne 'OK') { throw 'null decimal query failed' }
    $nullResult = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($parts[3])) | ConvertFrom-Json
    if ($nullResult.rows[0][0].t -ne 'null') { throw 'null decimal differs' }
    $tooPrecise = '0.12345678901234567890123456789'
    Send-Worker ("MUTATE`tprecision-reject`t" + (Encode-Value 'UPDATE sample_values SET amount=? WHERE id=1') + "`tD:" + (Encode-Value $tooPrecise))
    Expect-Worker "EXEC`tprecision-reject`tPARAMETER_REJECTED"
    Send-Worker ("EXEC`tprecision-check`t" + (Encode-Value 'SELECT amount FROM sample_values WHERE id=1'))
    Expect-Worker "EXEC`tprecision-check`tSTARTED"; Expect-Worker ("RESULT`tprecision-check`tOK`t" + (Encode-Value '12345678901234567890.1234'))
    $many = 'SELECT a.id FROM items AS a, items AS b'
    Send-Worker ("QUERY`tlimit`t" + (Encode-Value $many))
    Expect-Worker "EXEC`tlimit`tSTARTED"
    $read = $worker.StandardOutput.ReadLineAsync()
    if (-not $read.Wait(30000)) { throw 'limited query timeout' }
    $parts = $read.Result.Split("`t")
    if ($parts.Length -ne 4 -or $parts[2] -ne 'OK') { throw 'limited query failed' }
    $limited = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($parts[3])) | ConvertFrom-Json
    if ($limited.rows.Count -ne 1000 -or -not $limited.truncated) { throw 'row limit not enforced' }
    Send-Worker 'BEGIN'; Expect-Worker "BEGIN`tSTARTED"; Expect-Worker "BEGIN`tOK"
    Send-Worker ("MUTATE`tupdate`t" + (Encode-Value 'UPDATE items SET id=? WHERE id=?') + "`tI:" + (Encode-Value '100') + "`tI:" + (Encode-Value '0'))
    Expect-Worker "EXEC`tupdate`tSTARTED"; Expect-Worker ("RESULT`tupdate`tOK`t" + (Encode-Value '1'))
    Send-Worker 'CLOSE'; Expect-Worker "CLOSE`tUNCOMMITTED"
    Send-Worker 'QUIT'; Expect-Worker "QUIT`tUNCOMMITTED"
    Send-Worker ("EXEC`tstill-open`t" + (Encode-Value 'SELECT COUNT(*) FROM items WHERE id=100'))
    Expect-Worker "EXEC`tstill-open`tSTARTED"; Expect-Worker ("RESULT`tstill-open`tOK`t" + (Encode-Value '1'))
    Send-Worker ("QUERY`theavy`t" + (Encode-Value 'SELECT COUNT(*) FROM items AS a, items AS b, items AS c, items AS d, items AS e'))
    Expect-Worker "EXEC`theavy`tSTARTED"
    Start-Sleep -Milliseconds 200
    Send-Worker "STOP`theavy"; Expect-Worker "STOP`theavy`tREQUESTED"
    if ($FailCancel) { Expect-Worker "CANCEL`theavy`tFAILED" }
    Send-Worker "STOP`theavy"; Expect-Worker "STOP`theavy`tALREADY_REQUESTED"
    Send-Worker ("EXEC`tfollowing`t" + (Encode-Value 'SELECT 1'))
    Expect-Worker "EXEC`tfollowing`tBUSY"
    if ($DelayCancel) {
        Expect-Worker "TEST_QUERY`theavy`tFINISHED"
        Send-Worker "STOP`theavy"; Expect-Worker "STOP`theavy`tPENDING"
        Send-Worker ("EXEC`tduring-cancel`t" + (Encode-Value 'SELECT 1')); Expect-Worker "EXEC`tduring-cancel`tBUSY"
        Send-Worker 'CLOSE'; Expect-Worker "CLOSE`tBUSY"
    }
    Expect-Worker "RESULT`theavy`tUNKNOWN"
    Send-Worker ("EXEC`tunknown`t" + (Encode-Value 'SELECT 1'))
    Expect-Worker "EXEC`tunknown`tSTATE_UNKNOWN"
    Send-Worker 'ROLLBACK'; Expect-Worker "ROLLBACK`tSTARTED"; Expect-Worker "ROLLBACK`tOK"
    Send-Worker ("EXEC`tcheck`t" + (Encode-Value 'SELECT COUNT(*) FROM items WHERE id=0'))
    Expect-Worker "EXEC`tcheck`tSTARTED"; Expect-Worker ("RESULT`tcheck`tOK`t" + (Encode-Value '1'))
    Send-Worker "STOP`theavy"; Expect-Worker "STOP`theavy`tNOT_RUNNING"
    Send-Worker 'BEGIN'; Expect-Worker "BEGIN`tSTARTED"; Expect-Worker "BEGIN`tOK"
    $updateSql = 'UPDATE sample_values SET label=?, amount=? WHERE id=?'
    Send-Worker ("MUTATE`tcommit-update`t" + (Encode-Value $updateSql) + "`tN:`tD:" + (Encode-Value '12345678901234567890.1234') + "`tI:" + (Encode-Value '1'))
    Expect-Worker "EXEC`tcommit-update`tSTARTED"; Expect-Worker ("RESULT`tcommit-update`tOK`t" + (Encode-Value '1'))
    Send-Worker 'COMMIT'; Expect-Worker "COMMIT`tSTARTED"
    Send-Worker ("EXEC`tduring-commit`t" + (Encode-Value 'SELECT 1')); Expect-Worker "EXEC`tduring-commit`tBUSY"
    Send-Worker "STOP`tduring-commit"; Expect-Worker "STOP`tduring-commit`tCONTROL_RUNNING"
    Send-Worker 'CLOSE'; Expect-Worker "CLOSE`tBUSY"
    Expect-Worker "COMMIT`tOK"
    Send-Worker 'CLOSE'; Expect-Worker "CLOSE`tOK"
    Send-Worker ("OPEN`t" + (Encode-Value "Driver={Microsoft Access Driver (*.mdb, *.accdb)};DBQ=$database;")); Expect-Worker "OPEN`tOK"
    $verifySql = 'SELECT label, amount FROM sample_values WHERE id=?'
    Send-Worker ("QUERY`tcommitted`t" + (Encode-Value $verifySql) + "`tI:" + (Encode-Value '1'))
    Expect-Worker "EXEC`tcommitted`tSTARTED"
    $read = $worker.StandardOutput.ReadLineAsync()
    if (-not $read.Wait(30000)) { throw 'committed query timeout' }
    $parts = $read.Result.Split("`t")
    if ($parts.Length -ne 4 -or $parts[2] -ne 'OK') { throw 'committed query failed' }
    $committed = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($parts[3])) | ConvertFrom-Json
    if ($committed.rows.Count -ne 1 -or $committed.rows[0][0].t -ne 'null' -or $committed.rows[0][1].v -ne '12345678901234567890.1234') { throw 'committed values differ' }
    Send-Worker 'BEGIN'; Expect-Worker "BEGIN`tSTARTED"; Expect-Worker "BEGIN`tOK"
    Send-Worker ("MUTATE`tdiscard-update`t" + (Encode-Value 'UPDATE items SET id=200 WHERE id=0'))
    Expect-Worker "EXEC`tdiscard-update`tSTARTED"; Expect-Worker ("RESULT`tdiscard-update`tOK`t" + (Encode-Value '1'))
    Send-Worker 'DISCARD'; Expect-Worker "DISCARD`tCLOSED_OUTCOME_UNKNOWN"
    Send-Worker ("OPEN`t" + (Encode-Value "Driver={Microsoft Access Driver (*.mdb, *.accdb)};DBQ=$database;")); Expect-Worker "OPEN`tOK"
    Send-Worker ("EXEC`tdiscard-check`t" + (Encode-Value 'SELECT COUNT(*) FROM items WHERE id=0'))
    Expect-Worker "EXEC`tdiscard-check`tSTARTED"; Expect-Worker ("RESULT`tdiscard-check`tOK`t" + (Encode-Value '1'))
    Send-Worker ("QUERY`tbad`t" + (Encode-Value 'SELECT * FROM safesql_missing_table'))
    Expect-Worker "EXEC`tbad`tSTARTED"
    $badResponse = $worker.StandardOutput.ReadLineAsync()
    if (-not $badResponse.Wait(30000)) { throw 'SQL error response timeout' }
    if ($badResponse.Result -cnotmatch '^RESULT\tbad\tERROR_UNKNOWN\t[A-Z0-9]{5}$') { throw 'SQL error SQLSTATE missing or invalid' }
    Send-Worker 'CLOSE'; Expect-Worker "CLOSE`tSTATE_UNKNOWN"
    Send-Worker 'QUIT'; Expect-Worker "QUIT`tSTATE_UNKNOWN"
    Send-Worker 'DISCARD'; Expect-Worker "DISCARD`tCLOSED_OUTCOME_UNKNOWN"
    Send-Worker ("OPEN`t" + (Encode-Value "Driver={Microsoft Access Driver (*.mdb, *.accdb)};DBQ=$database;")); Expect-Worker "OPEN`tOK"
    Send-Worker 'QUIT'; Expect-Worker "CLOSE`tOK"
    if (-not $worker.WaitForExit(5000)) { throw 'worker did not exit' }
    if ($worker.ExitCode -ne 0) { throw 'worker exited with an error' }
    $env:SAFESQL_TEST_ODBC_WORKER = $exe
    $env:SAFESQL_TEST_ODBC_HANG_BEFORE = $hangBefore
    $env:SAFESQL_TEST_ODBC_HANG_AFTER = $hangAfter
    $env:SAFESQL_TEST_ACCESS_PATH = $database
    if ($FailCancel) { $env:SAFESQL_WORKER_TEST_CANCEL_FAIL = '1' }
    if ($TestFilter) {
        cargo test -p safesql-core --features odbc-worker-experimental --offline --test odbc_worker_bridge -- $TestFilter --ignored --test-threads=1
    } else {
        cargo test -p safesql-core --features odbc-worker-experimental --offline --test odbc_worker_bridge -- --ignored --test-threads=1
    }
    if ($LASTEXITCODE -ne 0) { throw 'Rust worker integration failed' }
    if ($TauriBoundary) {
        cargo test --manifest-path src-tauri/Cargo.toml --features experimental-odbc-worker --locked --offline experimental_access_discard_on_disconnect -- --ignored --test-threads=1
        if ($LASTEXITCODE -ne 0) { throw 'Tauri discard test failed' }
        cargo test --manifest-path src-tauri/Cargo.toml --features experimental-odbc-worker --locked --offline experimental_access_stop_through_tauri_boundary -- --ignored --test-threads=1
        if ($LASTEXITCODE -ne 0) { throw 'Tauri worker integration failed' }
        if ($DelayCancel) {
            $env:SAFESQL_WORKER_TEST_CANCEL_DELAY = '1'
            cargo test --manifest-path src-tauri/Cargo.toml --features experimental-odbc-worker --locked --offline experimental_federated_force_checks_target_and_marks_unknown -- --ignored --test-threads=1
            if ($LASTEXITCODE -ne 0) { throw 'Tauri federated force test failed' }
        }
    }
    Write-Output ("worker_prototype: delay_cancel=$DelayCancel; fail_cancel=$FailCancel; parameterized rows, updates, cancellation and rollback checks passed")
} finally {
    Remove-Item Env:SAFESQL_TEST_ODBC_WORKER -ErrorAction SilentlyContinue
    Remove-Item Env:SAFESQL_TEST_ODBC_HANG_BEFORE -ErrorAction SilentlyContinue
    Remove-Item Env:SAFESQL_TEST_ODBC_HANG_AFTER -ErrorAction SilentlyContinue
    Remove-Item Env:SAFESQL_TEST_ACCESS_PATH -ErrorAction SilentlyContinue
    Remove-Item Env:SAFESQL_WORKER_TEST_CANCEL_FAIL -ErrorAction SilentlyContinue
    Remove-Item Env:SAFESQL_WORKER_TEST_CANCEL_DELAY -ErrorAction SilentlyContinue
    if ($null -ne $worker) { if (-not $worker.HasExited) { $worker.Kill(); $worker.WaitForExit() }; $worker.Dispose() }
    if ($null -ne $connection) { if ($connection.State -ne 0) { $connection.Close() }; [void][Runtime.InteropServices.Marshal]::ReleaseComObject($connection) }
    if ($null -ne $catalog) { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($catalog) }
    foreach ($item in @($database, $exe, $hangBefore, $hangAfter, ($hangBefore + '.marker'), ($hangAfter + '.marker'))) { if (Test-Path -LiteralPath $item) { Remove-Item -LiteralPath $item } }
    if (Test-Path -LiteralPath $root) {
        if ((Get-ChildItem -LiteralPath $root -Force | Measure-Object).Count -eq 0) { Remove-Item -LiteralPath $root }
        else { Write-Output ("cleanup_pending: " + $root) }
    }
}
