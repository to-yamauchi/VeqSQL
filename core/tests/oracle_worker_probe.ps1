# Connect only to the dedicated temporary Oracle container. Never print credentials.
param([switch]$SqlPlusOnly, [switch]$Standard, [switch]$StandardPlain, [switch]$UnicodeStandardProbe, [switch]$UnicodeLobProbe, [switch]$UnicodeProcessProbe, [switch]$TwoSchemas, [switch]$TauriBoundary, [switch]$PackagedBoundary, [switch]$PackagedStopOnly, [switch]$PackagedInputOnly, [switch]$UiFixture, [switch]$EvidenceUiFixture, [switch]$ServerLoss, [switch]$ConnectOnly, [switch]$SchemaProbe, [switch]$SchemaRestrictions, [switch]$SchemaSqlProbe, [switch]$UnicodeBindProbe, [switch]$UnicodeCancelProbe, [switch]$UnicodeReaderProbe, [switch]$BinaryLobProbe, [switch]$ManagedBinaryLobProbe, [switch]$ForceWideProbe, [string]$WorkerExe = '', [ValidateSet('','table','owner','both')][string]$SchemaColumnRestricted = '', [ValidateSet('','uid','pwd','dbq')][string]$BraceMode = '')
$ErrorActionPreference = 'Stop'
$container = 'safesql-oracle-recovery-20261120'
$client = 'D:\SafeSQL-oracle-client-20261120\instantclient_23_26'
$worker = $WorkerExe
$generatedWorker = $null
$state = & docker inspect --format '{{.State.Status}} {{if .State.Health}}{{.State.Health.Status}}{{end}}' $container
if ($LASTEXITCODE -ne 0 -or $state -ne 'running healthy') { throw '専用Oracleコンテナーが稼働していません' }
if ($ServerLoss) {
    $inspection = & docker inspect $container | ConvertFrom-Json
    $testId = $inspection[0].Id
    $testLabel = $inspection[0].Config.Labels.'safesql.test'
    $testImage = $inspection[0].Config.Image
    $inspection = $null
    if ($LASTEXITCODE -ne 0 -or $testId -notmatch '^[a-f0-9]{64}$' -or $testLabel -ne 'oracle-server-loss' -or $testImage -ne 'container-registry.oracle.com/database/free:latest-lite') {
        throw '障害試験専用のOracleコンテナーを識別できません'
    }
    $env:SAFESQL_TEST_ORACLE_CONTAINER_ID = $testId
}
$secret = 'Sa1' + [guid]::NewGuid().ToString('N').Substring(0,20)
try {
    $sql = "whenever sqlerror exit failure`nset echo off`nalter session set container=FREEPDB1;`ndeclare n number; begin select count(*) into n from dba_users where username='SAFESQL_TEST'; if n=0 then execute immediate 'create user safesql_test identified by `"$secret`"'; else execute immediate 'alter user safesql_test identified by `"$secret`"'; end if; end;`n/`ngrant create session, create table, create view, unlimited tablespace to safesql_test;`nexit`n"
    $null = $sql | & docker exec -i $container sqlplus -s / as sysdba 2>&1
    if ($LASTEXITCODE -ne 0) { throw '専用ユーザーを準備できません' }
    if ($TwoSchemas -or $Standard) {
        $sql = "whenever sqlerror exit failure`nset echo off`nalter session set container=FREEPDB1;`ndeclare n number; begin select count(*) into n from dba_users where username='SAFESQL_OTHER'; if n=0 then execute immediate 'create user safesql_other identified by `"$secret`"'; end if; end;`n/`ngrant create session, create table, unlimited tablespace to safesql_other;`ndeclare n number; begin select count(*) into n from dba_tables where owner='SAFESQL_OTHER' and table_name='SAFESQL_SHARED'; if n=0 then execute immediate 'create table safesql_other.safesql_shared (foreign_only NUMBER)'; end if; end;`n/`ngrant select on safesql_other.safesql_shared to safesql_test;`nexit`n"
        $null = $sql | & docker exec -i $container sqlplus -s / as sysdba 2>&1
        if ($LASTEXITCODE -ne 0) { throw 'dedicated second schema preparation failed' }
        $env:SAFESQL_TEST_ORACLE_TWO_SCHEMAS = '1'
    }
    $env:PATH = "$client;$env:PATH"
    if ($ManagedBinaryLobProbe) {
        $connection = New-Object System.Data.Odbc.OdbcConnection
        $probeStep = 'connect'
        try {
            $connection.ConnectionString = "Driver={Oracle in instantclient_23_26};Dbq=//127.0.0.1:11521/FREEPDB1;Uid=safesql_test;Pwd=$secret;"
            $connection.Open()
            $command = $connection.CreateCommand()
            $command.CommandText = "SELECT payload FROM (SELECT 1 id, TO_CLOB(UNISTR('\65E5\D83D\DE00')) payload FROM DUAL UNION ALL SELECT 2, TO_CLOB(NULL) FROM DUAL UNION ALL SELECT 3, TO_CLOB('A') || TO_CLOB(CHR(0)) || TO_CLOB('B') FROM DUAL UNION ALL SELECT 4, TO_CLOB(UNISTR('\65E5\D83D\DE00')) || RPAD(TO_CLOB('x'),99999,'x') FROM DUAL UNION ALL SELECT 5, TO_CLOB(UNISTR('\65E5\D83D\DE00')) || RPAD(TO_CLOB('x'),99999,'x') FROM DUAL UNION ALL SELECT 6, TO_CLOB(UNISTR('\65E5\D83D\DE00')) || RPAD(TO_CLOB('ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789'),99999,'ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789') FROM DUAL UNION ALL SELECT 7, TO_CLOB(UNISTR('\65E5\D83D\DE00')) || RPAD(TO_CLOB('ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789'),99999,'ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789') FROM DUAL) ORDER BY id"
            $probeStep = 'execute'
            $reader = $command.ExecuteReader([System.Data.CommandBehavior]::SequentialAccess)
            try {
                $unicode = -join ([char[]]@(0x65E5,0xD83D,0xDE00))
                $pattern = ('ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789' * 2778).Substring(0,99999)
                $values = @($unicode, $null, ("A" + [char]0 + "B"), ($unicode + ('x' * 99999)), ($unicode + ('x' * 99999)), ($unicode + $pattern), ($unicode + $pattern))
                $decoder = New-Object System.Text.UTF8Encoding($false,$true)
                $mismatches = 0
                for ($row = 0; $row -lt $values.Count; $row++) {
                    $probeStep = 'read-row-' + $row
                    if (!$reader.Read()) { throw 'managed CLOB row missing' }
                    if ($null -eq $values[$row]) { if (!$reader.IsDBNull(0)) { throw 'managed CLOB NULL differs' }; continue }
                    if ($reader.IsDBNull(0)) { throw 'managed CLOB value is unexpectedly NULL' }
                    $stream = New-Object System.IO.MemoryStream
                    try {
                        $probeStep = 'get-bytes-row-' + $row
                        $bufferSize = if ($row -eq 4 -or $row -eq 6) { 500000 } else { 1024 }
                        $buffer = New-Object byte[] $bufferSize
                        [long]$offset = 0
                        while (($count = $reader.GetBytes(0,$offset,$buffer,0,$buffer.Length)) -gt 0) {
                            $stream.Write($buffer,0,[int]$count); $offset += $count
                            if ($offset -gt 500000) { throw 'managed CLOB limit exceeded' }
                        }
                        $probeStep = 'compare-row-' + $row + '-bytes-' + $offset
                        $actual = $stream.ToArray()
                        $expected = $decoder.GetBytes($values[$row])
                        $same = [Convert]::ToBase64String($actual) -ceq [Convert]::ToBase64String($expected)
                        $firstDifference = -1
                        if (!$same) {
                            $mismatches++
                            $limit = [Math]::Min($actual.Length, $expected.Length)
                            for ($index = 0; $index -lt $limit; $index++) { if ($actual[$index] -ne $expected[$index]) { $firstDifference = $index; break } }
                            if ($firstDifference -eq -1) { $firstDifference = $limit }
                            # Synthetic test data only; inspect a short byte window without exposing connection details.
                            $start = [Math]::Max(0, $firstDifference - 4)
                            $length = [Math]::Min(16, $limit - $start)
                            if ($length -gt 0) {
                                $actualWindow = [BitConverter]::ToString($actual, $start, $length)
                                $expectedWindow = [BitConverter]::ToString($expected, $start, $length)
                                Write-Output ('managed_clob_window=' + $start + '; actual=' + $actualWindow + '; expected=' + $expectedWindow)
                            }
                            $differences = [System.Collections.Generic.List[int]]::new()
                            for ($index = 0; $index -lt $limit; $index++) { if ($actual[$index] -ne $expected[$index]) { $differences.Add($index) } }
                            $firstOffsets = ($differences | Select-Object -First 8) -join ','
                            Write-Output ('managed_clob_differences=' + $differences.Count + '; first_offsets=' + $firstOffsets)
                        } elseif ($decoder.GetString($actual) -cne $values[$row]) { throw 'strict UTF-8 decode differs' }
                        Write-Output ('managed_clob_row=' + $row + '; buffer=' + $bufferSize + '; bytes=' + $offset + '; exact=' + $same + '; first_difference=' + $firstDifference)
                    } finally { $stream.Dispose() }
                }
                if ($reader.Read()) { throw 'managed CLOB row count differs' }
                if ($mismatches -ne 0) { throw 'managed CLOB value differs' }
                Write-Output 'oracle_managed_binary_clob=ok'
            } finally { $reader.Dispose(); $command.Dispose() }
        } catch { throw ('managed CLOB binary probe failed: stage=' + $probeStep + '; error=' + $_.Exception.GetBaseException().GetType().Name) }
        finally { $connection.Dispose() }
        return
    }
    if ($UnicodeBindProbe -or $UnicodeCancelProbe -or $UnicodeReaderProbe -or $BinaryLobProbe) {
        . (Join-Path $PSScriptRoot 'oracle_unicode_bind_probe.ps1')
        $wideAttribute = if ($ForceWideProbe) { 'FWC=T;' } else { '' }
        Invoke-OracleUnicodeBindProbe "Driver={Oracle in instantclient_23_26};Dbq=//127.0.0.1:11521/FREEPDB1;Uid=safesql_test;Pwd=$secret;$wideAttribute" -TestCancel:$UnicodeCancelProbe -TestReader:$UnicodeReaderProbe -TestBinaryLob:$BinaryLobProbe
        return
    }
    if ($SchemaProbe -or $SchemaRestrictions -or $SchemaColumnRestricted -or $SchemaSqlProbe) {
        $connection = New-Object System.Data.Odbc.OdbcConnection
        try {
            $connection.ConnectionString = "Driver={Oracle in instantclient_23_26};Dbq=//127.0.0.1:11521/FREEPDB1;Uid=safesql_test;Pwd=$secret;"
            $connection.Open()
            if ($SchemaRestrictions) {
                $schema = $connection.GetSchema('Restrictions')
                foreach ($row in $schema.Rows) {
                    if ($row.CollectionName -eq 'Columns') { Write-Output ('restriction=' + $row.RestrictionName + '; ordinal=' + $row.RestrictionNumber) }
                }
                return
            }
            if ($SchemaSqlProbe) {
                $command = $connection.CreateCommand()
                # The restricted-column probe creates the dedicated fixture before failing.
                $command.CommandText = 'SELECT owner, table_name, column_name, data_type, column_id FROM all_tab_columns WHERE owner = ? AND table_name = ? ORDER BY column_id'
                $null = $command.Parameters.AddWithValue('', 'SAFESQL_TEST')
                $null = $command.Parameters.AddWithValue('', 'SAFESQL_SCHEMA_CHECK')
                $reader = $command.ExecuteReader()
                $count = 0
                try { while ($reader.Read()) { Write-Output ('column=' + $reader.GetString(2) + '; type=' + $reader.GetString(3)); $count++ } } finally { $reader.Dispose() }
                if ($count -ne 2) { throw 'dedicated column count mismatch' }
                $command.Parameters.Clear()
                $command.CommandText = "SELECT c.column_name, c.position FROM user_constraints k JOIN user_cons_columns c ON c.constraint_name=k.constraint_name AND c.table_name=k.table_name WHERE k.constraint_type='P' AND k.table_name=? ORDER BY c.position"
                $null = $command.Parameters.AddWithValue('', 'SAFESQL_SCHEMA_CHECK')
                $reader = $command.ExecuteReader()
                $count = 0
                try { while ($reader.Read()) { Write-Output ('primary_key=' + $reader.GetString(0) + '; position=' + $reader.GetValue(1)); $count++ } } finally { $reader.Dispose() }
                if ($count -ne 1) { throw 'dedicated primary key count mismatch' }
                $command.Parameters.Clear()
                $command.CommandText = 'DROP TABLE SAFESQL_SCHEMA_CHECK PURGE'
                $null = $command.ExecuteNonQuery()
                return
            }
            if ($SchemaColumnRestricted) {
                $command = $connection.CreateCommand()
                $command.CommandText = 'BEGIN EXECUTE IMMEDIATE ''CREATE TABLE SAFESQL_SCHEMA_CHECK (ID NUMBER(9) PRIMARY KEY, LABEL VARCHAR2(40))''; EXCEPTION WHEN OTHERS THEN IF SQLCODE != -955 THEN RAISE; END IF; END;'
                $null = $command.ExecuteNonQuery()
                $restrictions = [string[]]@($null,$null,$null,$null)
                if ($SchemaColumnRestricted -eq 'owner' -or $SchemaColumnRestricted -eq 'both') { $restrictions[1] = 'SAFESQL_TEST' }
                if ($SchemaColumnRestricted -eq 'table' -or $SchemaColumnRestricted -eq 'both') { $restrictions[2] = 'SAFESQL_SCHEMA_CHECK' }
                $schema = $connection.GetSchema('Columns', $restrictions)
                Write-Output ('RestrictedColumns: columns=' + (($schema.Columns | ForEach-Object { $_.ColumnName }) -join ',') + '; rows=' + $schema.Rows.Count)
                $command.CommandText = 'DROP TABLE SAFESQL_SCHEMA_CHECK PURGE'
                $null = $command.ExecuteNonQuery()
                return
            }
            foreach ($kind in @('Tables', 'Views', 'Columns')) {
                try {
                    $schema = $connection.GetSchema($kind)
                    Write-Output ($kind + ': columns=' + (($schema.Columns | ForEach-Object { $_.ColumnName }) -join ',') + '; rows=' + $schema.Rows.Count)
                } catch { Write-Output ($kind + ': unavailable') }
            }
        } finally { $connection.Dispose() }
        return
    }
    if ($SqlPlusOnly) {
        $info = New-Object System.Diagnostics.ProcessStartInfo
        $plusClient = 'D:\SafeSQL-oracle-sqlplus-probe-20261120\instantclient_23_26'
        $info.FileName = Join-Path $plusClient 'sqlplus.exe'
        $info.EnvironmentVariables['PATH'] = "$plusClient;$env:PATH"
        $info.Arguments = '-L /nolog'
        $info.UseShellExecute = $false
        $info.CreateNoWindow = $true
        $info.RedirectStandardInput = $true
        $info.RedirectStandardOutput = $true
        $info.RedirectStandardError = $true
        $process = [System.Diagnostics.Process]::Start($info)
        try {
            $process.StandardInput.WriteLine('whenever sqlerror exit failure')
            $process.StandardInput.WriteLine("connect safesql_test/$secret@//127.0.0.1:11521/FREEPDB1")
            $process.StandardInput.WriteLine("select 'SAFESQL_OK' from dual;")
            $process.StandardInput.WriteLine('exit')
            $process.StandardInput.Close()
            if (-not $process.WaitForExit(20000)) { $process.Kill(); $process.WaitForExit(); throw 'SQLPlus接続が時間切れになりました' }
            $output = $process.StandardOutput.ReadToEnd()
            if ($process.ExitCode -ne 0 -or $output -notmatch '(?m)^SAFESQL_OK\s*$') { throw 'SQLPlusの接続・SELECTを確認できません' }
            Write-Output 'sqlplus_connection_and_select=ok'
        } finally { $process.Dispose() }
        return
    }
    if (-not $worker) {
        $generatedWorker = Join-Path $env:TEMP ('safesql-oracle-worker-' + [guid]::NewGuid().ToString('N') + '.exe')
        $compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
        & (Join-Path $PSScriptRoot '..\..\src-tauri\worker\build-worker.ps1') -OutputPath $generatedWorker -TestHooks
        if ($LASTEXITCODE -ne 0) { throw '試作ワーカーをビルドできません' }
        $worker = $generatedWorker
    }
    $env:SAFESQL_TEST_ODBC_WORKER = $worker
    $env:SAFESQL_TEST_BRACE_MODE = $BraceMode
    $env:SAFESQL_TEST_ORACLE_PASSWORD = $secret
    $env:CARGO_TARGET_DIR = 'D:\SafeSQL-fileio-build-20261119'
    if ($ServerLoss) {
        cargo test -p safesql-core --features odbc-worker-experimental --locked --offline --test oracle_worker_connect oracle_worker_server_loss_during_query -- --ignored --test-threads=1 --nocapture
    } elseif ($ConnectOnly) {
        cargo test -p safesql-core --features odbc-worker-experimental --locked --offline --test oracle_worker_connect oracle_worker_connect_select_and_close -- --ignored --test-threads=1 --nocapture
    } elseif ($EvidenceUiFixture) {
        cargo test -p safesql-core --all-features --locked --offline --test oracle_evidence_ui_fixture prepare_evidence_ui_fixture -- --ignored --test-threads=1
    } elseif ($UiFixture) {
        cargo test -p safesql-core --all-features --locked --offline --test oracle_ui_fixture prepare_oracle_ui_fixture -- --ignored --test-threads=1
    } elseif ($Standard -or $StandardPlain -or $UnicodeStandardProbe -or $UnicodeLobProbe -or $UnicodeProcessProbe) {
        $env:SAFESQL_TEST_ORACLE_ODBC = 'Driver={Oracle in instantclient_23_26};Dbq=//127.0.0.1:11521/FREEPDB1;'
        if ($UnicodeProcessProbe) {
            cargo build -p safesql-core --all-features --locked --offline --example oracle_wide_process_probe
            if ($LASTEXITCODE -ne 0) { throw 'dedicated Rust Unicode process build failed' }
            $env:SAFESQL_TEST_WIDE_PROCESS = Join-Path $env:CARGO_TARGET_DIR 'debug\examples\oracle_wide_process_probe.exe'
            cargo test -p safesql-core --all-features --locked --offline --test oracle oracle_unicode_through_rust_process -- --ignored --test-threads=1
        } elseif ($UnicodeLobProbe) {
            cargo test -p safesql-core --all-features --locked --offline --test oracle oracle_unicode_lob -- --ignored --test-threads=1
        } elseif ($UnicodeStandardProbe) {
            cargo test -p safesql-core --all-features --locked --offline --test oracle oracle_unicode_byte_same_transaction -- --ignored --test-threads=1
        } elseif ($StandardPlain) {
            cargo test -p safesql-core --all-features --locked --offline --test oracle connects_with_unbraced_test_credentials -- --ignored --test-threads=1
        } else {
            cargo test -p safesql-core --all-features --locked --offline --test oracle -- --ignored --test-threads=1
        }
    } else {
        if ($env:VEQSQL_ORACLE_TEST_FILTER) {
            cargo test -p safesql-core --features odbc-worker-experimental --locked --offline --test oracle_worker_connect $env:VEQSQL_ORACLE_TEST_FILTER -- --ignored --test-threads=1 --nocapture
        } else {
            cargo test -p safesql-core --features odbc-worker-experimental --locked --offline --test oracle_worker_connect -- --ignored --test-threads=1 --nocapture --skip oracle_worker_server_loss_during_query
        }
    }
    if ($LASTEXITCODE -ne 0) { throw '専用Oracle接続試験に失敗しました' }
    if ($TauriBoundary) {
        $env:SAFESQL_EXPERIMENTAL_ODBC_WORKER = $worker
        cargo test --manifest-path src-tauri/Cargo.toml --features experimental-odbc-worker --locked --offline experimental_oracle_stop_through_tauri_boundary -- --ignored --test-threads=1
        if ($LASTEXITCODE -ne 0) { throw 'dedicated Oracle Tauri boundary test failed' }
    }
    if ($PackagedBoundary -or $PackagedStopOnly) {
        cargo test --manifest-path src-tauri/Cargo.toml --features packaged-odbc-worker --locked --offline packaged_oracle_stop_through_tauri_boundary -- --ignored --test-threads=1
        if ($LASTEXITCODE -ne 0) { throw 'dedicated packaged Oracle Tauri boundary test failed' }
    }
    if ($PackagedBoundary -or $PackagedInputOnly) {
        cargo test --manifest-path src-tauri/Cargo.toml --features packaged-odbc-worker --locked --offline packaged_oracle_unicode_input_integrity -- --ignored --test-threads=1
        if ($LASTEXITCODE -ne 0) { throw 'dedicated packaged Oracle Unicode input test failed' }
    }
    if ($PackagedBoundary) {
        cargo test --manifest-path src-tauri/Cargo.toml --features packaged-odbc-worker --locked --offline packaged_oracle_precision_through_excel -- --ignored --test-threads=1
        if ($LASTEXITCODE -ne 0) { throw 'dedicated packaged Oracle precision test failed' }
    }
} finally {
    Remove-Item Env:SAFESQL_TEST_ODBC_WORKER -ErrorAction SilentlyContinue
    Remove-Item Env:SAFESQL_TEST_BRACE_MODE -ErrorAction SilentlyContinue
    Remove-Item Env:SAFESQL_TEST_ORACLE_PASSWORD -ErrorAction SilentlyContinue
    Remove-Item Env:SAFESQL_TEST_ORACLE_ODBC -ErrorAction SilentlyContinue
    Remove-Item Env:SAFESQL_TEST_WIDE_PROCESS -ErrorAction SilentlyContinue
    Remove-Item Env:SAFESQL_TEST_ORACLE_TWO_SCHEMAS -ErrorAction SilentlyContinue
    Remove-Item Env:SAFESQL_TEST_ORACLE_CONTAINER_ID -ErrorAction SilentlyContinue
    Remove-Item Env:SAFESQL_EXPERIMENTAL_ODBC_WORKER -ErrorAction SilentlyContinue
    if ($generatedWorker -and (Test-Path -LiteralPath $generatedWorker)) { Remove-Item -LiteralPath $generatedWorker -ErrorAction Stop }
    $secret = $null
    $sql = $null
}
