# Dedicated local fixtures only. Start/stop servers through Local Service Console.
param([string]$WorkerExe='D:\VeqSQL-oracle-managed-worker-20261122.exe')
$ErrorActionPreference='Stop'
$fixture=docker inspect safesql-oracle-recovery-20261120 | ConvertFrom-Json
if($LASTEXITCODE -ne 0 -or $fixture[0].Config.Labels.'safesql.test' -ne 'oracle-server-loss' -or $fixture[0].Config.Image -ne 'container-registry.oracle.com/database/free:latest-lite'){throw 'Dedicated Oracle fixture not found'}
$oraclePassword='VeqMatrix'+[guid]::NewGuid().ToString('N')
$accessFile=Join-Path 'D:\' ('VeqSQL-all-db-matrix-'+[guid]::NewGuid().ToString('N')+'.accdb')
Copy-Item -LiteralPath (Join-Path $PSScriptRoot '..\..\samples\Access\VeqSQL_Sample.accdb') -Destination $accessFile
$originalCa=$env:SSL_CERT_FILE
try {
    $fixtureSql="whenever sqlerror exit failure`nalter session set container=FREEPDB1;`nalter user safesql_test identified by `"$oraclePassword`";`nexit`n"
    $null=$fixtureSql | docker exec -i safesql-oracle-recovery-20261120 sqlplus -s / as sysdba
    if($LASTEXITCODE -ne 0){throw 'Dedicated Oracle test account preparation failed'}
    $configs=@(
        @{id='sqlite';name='SQLite';kind='sqlite';database=':memory:'},
        @{id='access';name='Access';kind='odbc';odbc_conn_str="Driver={Microsoft Access Driver (*.mdb, *.accdb)};DBQ={$accessFile};SAFESQL_MODE={access};"},
        @{id='pg';name='PostgreSQL';kind='postgres';host='127.0.0.1';port=15451;database='veqsql_direct';user='postgres'},
        @{id='mysql';name='MySQL';kind='mysql';host='127.0.0.1';port=15452;database='veqsql_direct';user='root'},
        @{id='maria';name='MariaDB';kind='mysql';host='127.0.0.1';port=15454;database='veqsql_direct';user='root'},
        @{id='mssql';name='SQL Server';kind='mssql';host='localhost';port=15455;database='master';user='sa'},
        @{id='oracle';name='Oracle';kind='odbc';user='safesql_test';odbc_conn_str='Driver={Oracle Managed Provider};DBQ=//127.0.0.1:11521/FREEPDB1;SAFESQL_MODE={oracle-direct};'}
    )
    $env:VEQSQL_TEST_TARGETS_JSON=$configs | ConvertTo-Json -Compress -Depth 4
    $env:VEQSQL_TEST_ORACLE_PASSWORD=$oraclePassword
    if (-not $env:VEQSQL_TEST_MSSQL_PASSWORD) { throw 'Set VEQSQL_TEST_MSSQL_PASSWORD for the disposable SQL Server fixture' }
    $env:SAFESQL_TEST_ODBC_WORKER=$WorkerExe
    $env:SSL_CERT_FILE='D:\VeqSQL-cross-tls-20261121\ca.pem'
    $env:CARGO_TARGET_DIR='D:\SafeSQL-core-fileio-tests-20261119'
    cargo test -p safesql-core --all-features --locked --offline --test federated_dml every_database_pair_supports_direct_insert_update_delete -- --ignored --test-threads=1 --nocapture
    if($LASTEXITCODE -ne 0){throw 'All-database matrix failed'}
} finally {
    $env:SSL_CERT_FILE=$originalCa
    foreach($key in @('VEQSQL_TEST_TARGETS_JSON','VEQSQL_TEST_ORACLE_PASSWORD','VEQSQL_TEST_MSSQL_PASSWORD','SAFESQL_TEST_ODBC_WORKER')){Remove-Item -LiteralPath "Env:$key" -ErrorAction SilentlyContinue}
    $oraclePassword=$null;$fixtureSql=$null
}
