# Dedicated temporary SQL Server container; no credentials are written to disk.
$ErrorActionPreference = 'Stop'
$container = 'safesql-mssql-readonly-probe-20261120'
$tls = Join-Path $env:TEMP 'safesql-mssql-tls-test-20261119'
$secret = 'Aa1!' + [guid]::NewGuid().ToString('N').Substring(0,20)
$job = $null
try {
    if ((& docker ps -a --filter "name=^/${container}$" --format '{{.Names}}') -contains $container) { throw 'Dedicated container name is already in use' }
    $job = Start-Job -ArgumentList $container,$tls,$secret -ScriptBlock {
        param($container, $tls, $secret)
        $env:MSSQL_SA_PASSWORD = $secret
        & docker run --rm --name $container -e ACCEPT_EULA=Y -e MSSQL_SA_PASSWORD -p 127.0.0.1:15433:1433 `
            --mount "type=bind,source=$tls\mssql.conf,target=/var/opt/mssql/mssql.conf,readonly" `
            --mount "type=bind,source=$tls\server.pem,target=/etc/safesql/server.pem,readonly" `
            --mount "type=bind,source=$tls\server.key,target=/etc/safesql/server.key,readonly" `
            mcr.microsoft.com/mssql/server:2022-latest
    }
    $env:SQLCMDPASSWORD = $secret
    $ready = $false
    for ($attempt = 0; $attempt -lt 90; $attempt++) {
        Start-Sleep -Seconds 1
        $ErrorActionPreference = 'Continue'
        & docker exec -e SQLCMDPASSWORD $container /opt/mssql-tools18/bin/sqlcmd -S localhost -U sa -C -l 2 -Q 'SELECT 1' -b 2>$null | Out-Null
        $ErrorActionPreference = 'Stop'
        if ($LASTEXITCODE -eq 0) { $ready = $true; break }
        if ($job.State -ne 'Running') { throw 'Dedicated container exited during startup' }
    }
    if (-not $ready) { throw 'Dedicated SQL Server did not become ready' }
    & docker exec -e SQLCMDPASSWORD $container /opt/mssql-tools18/bin/sqlcmd -S localhost -U sa -C -Q 'CREATE DATABASE safesql_test' -b | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Could not create dedicated test database' }
    $env:SAFESQL_TEST_MSSQL = "server=localhost,15433;database=safesql_test;user id=sa;password=$secret"
    $env:SSL_CERT_FILE = Join-Path $tls 'ca.pem'
    $env:CARGO_TARGET_DIR = 'D:\SafeSQL-core-fileio-tests-20261119'
    $manifest = Join-Path $PSScriptRoot '..\..\Cargo.toml'
    cargo test --manifest-path $manifest -p safesql-core --all-features --locked --offline --test mssql -- --ignored --test-threads=1
    if ($LASTEXITCODE -ne 0) { throw 'SQL Server integration tests failed' }
} finally {
    Remove-Item Env:SQLCMDPASSWORD -ErrorAction SilentlyContinue
    Remove-Item Env:SAFESQL_TEST_MSSQL -ErrorAction SilentlyContinue
    if ($null -ne $job) {
        & docker stop $container 2>$null | Out-Null
        Wait-Job $job -Timeout 20 | Out-Null
        Remove-Job $job -Force -ErrorAction SilentlyContinue
    }
}
