# Dedicated disposable Oracle container. Credentials remain in memory only.
$ErrorActionPreference = 'Stop'
$container = 'safesql-oracle-probe-20261120'
$client = 'D:\SafeSQL-oracle-client-20261120\instantclient_23_26'
$secret = 'Sa1' + [guid]::NewGuid().ToString('N').Substring(0,20)
$job = $null
try {
    if ((& docker ps -a --filter "name=^/${container}$" --format '{{.Names}}') -contains $container) { throw 'Dedicated container name is already in use' }
    $job = Start-Job -ArgumentList $container,$secret -ScriptBlock {
        param($container, $secret)
        $env:ORACLE_PWD = $secret
        & docker run --rm --name $container -e ORACLE_PWD -p 127.0.0.1:11521:1521 container-registry.oracle.com/database/free:latest-lite
    }
    $ready = $false
    for ($i = 0; $i -lt 600; $i++) {
        Start-Sleep -Seconds 1
        if ($job.State -ne 'Running') { throw 'Oracle container exited during startup' }
        $logs = & docker logs $container 2>$null
        if (($logs -join "`n") -match 'DATABASE IS READY TO USE') { $ready = $true; break }
    }
    if (-not $ready) { throw 'Oracle did not become ready' }
    Write-Output 'Oracle dedicated database is ready'
    $sql = "whenever sqlerror exit sql.sqlcode;`nalter session set container=FREEPDB1;`ncreate user safesql_test identified by `"$secret`";`ngrant create session, create table, create view, unlimited tablespace to safesql_test;`nexit`n"
    $sqlOutput = $sql | & docker exec -i $container sqlplus -s / as sysdba
    if ($LASTEXITCODE -ne 0) { $sqlOutput | Where-Object { $_ -match '^\s*(ORA-|SP2-)' } | Write-Output; throw 'Could not prepare Oracle test user' }
    $env:PATH = "$client;$env:PATH"
    $env:SAFESQL_TEST_ORACLE_ODBC = 'Driver={Oracle in instantclient_23_26};Dbq=//127.0.0.1:11521/FREEPDB1;'
    $env:SAFESQL_TEST_ORACLE_PASSWORD = $secret
    $env:CARGO_TARGET_DIR = 'D:\SafeSQL-core-fileio-tests-20261119'
    $manifest = Join-Path $PSScriptRoot '..\..\Cargo.toml'
    cargo test --manifest-path $manifest -p safesql-core --all-features --locked --offline --test oracle -- --ignored --test-threads=1 --nocapture
    if ($LASTEXITCODE -ne 0) { throw 'Oracle integration tests failed' }
} finally {
    Remove-Item Env:SAFESQL_TEST_ORACLE_ODBC -ErrorAction SilentlyContinue
    Remove-Item Env:SAFESQL_TEST_ORACLE_PASSWORD -ErrorAction SilentlyContinue
    if ($null -ne $job) {
        & docker stop $container 2>$null | Out-Null
        Wait-Job $job -Timeout 30 | Out-Null
        Remove-Job $job -Force -ErrorAction SilentlyContinue
    }
}
