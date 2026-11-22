# Dedicated SQL Server Developer container. Credentials stay in environment variables.
$ErrorActionPreference = 'Stop'
$container = 'safesql-mssql-comparison-cte-20261121'
$image = 'mcr.microsoft.com/mssql/server:2022-latest'
$tls = Join-Path $env:TEMP 'safesql-mssql-tls-test-20261119'
$id = $null
try {
    foreach ($file in @('mssql.conf','server.pem','server.key','ca.pem')) {
        if (-not (Test-Path -LiteralPath (Join-Path $tls $file))) { throw 'Dedicated TLS fixture is missing' }
    }
    if ((& docker ps -a --filter "name=^/${container}$" --format '{{.Names}}') -contains $container) { throw 'Dedicated container name is in use' }
    $secret = 'Aa1!' + [guid]::NewGuid().ToString('N')
    $env:MSSQL_SA_PASSWORD = $secret
    $id = (& docker run -d --name $container --label safesql.test=mssql-comparison-cte -e ACCEPT_EULA=Y -e MSSQL_PID=Developer -e MSSQL_SA_PASSWORD -p 127.0.0.1:15433:1433 `
        --mount "type=bind,source=$tls\mssql.conf,target=/var/opt/mssql/mssql.conf,readonly" `
        --mount "type=bind,source=$tls\server.pem,target=/etc/safesql/server.pem,readonly" `
        --mount "type=bind,source=$tls\server.key,target=/etc/safesql/server.key,readonly" $image).Trim()
    if ($LASTEXITCODE -ne 0 -or $id -notmatch '^[a-f0-9]{64}$') { throw 'Could not start dedicated SQL Server container' }
    $env:SQLCMDPASSWORD = $secret
    $ready = $false
    for ($i=0; $i -lt 180; $i++) {
        $previousPreference = $ErrorActionPreference
        $ErrorActionPreference = 'Continue'
        & docker exec -e SQLCMDPASSWORD $id /opt/mssql-tools18/bin/sqlcmd -S localhost -U sa -C -l 2 -Q 'SELECT 1' -b 2>$null | Out-Null
        $ErrorActionPreference = $previousPreference
        if ($LASTEXITCODE -eq 0) { $ready = $true; break }
        Start-Sleep -Seconds 1
    }
    if (-not $ready) { throw 'Dedicated SQL Server did not become ready' }
    & docker exec -e SQLCMDPASSWORD $id /opt/mssql-tools18/bin/sqlcmd -S localhost -U sa -C -Q 'CREATE DATABASE safesql_test' -b | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Could not create dedicated database' }
    $env:SAFESQL_TEST_MSSQL = "server=localhost,15433;database=safesql_test;user id=sa;password=$secret"
    $env:SSL_CERT_FILE = Join-Path $tls 'ca.pem'
    cargo test -p safesql-core --all-features --locked --offline --test mssql comparison_with_select_preserves_transaction_and_refuses_updates -- --ignored --test-threads=1
    if ($LASTEXITCODE -ne 0) { throw 'Dedicated SQL Server comparison test failed' }
} finally {
    Remove-Item Env:MSSQL_SA_PASSWORD,Env:SQLCMDPASSWORD,Env:SAFESQL_TEST_MSSQL,Env:SSL_CERT_FILE -ErrorAction SilentlyContinue
    $secret = $null
    if ($id -match '^[a-f0-9]{64}$') {
        $inspection = & docker inspect $id | ConvertFrom-Json
        if ($LASTEXITCODE -eq 0 -and $inspection[0].Id -eq $id -and $inspection[0].Config.Labels.'safesql.test' -eq 'mssql-comparison-cte' -and $inspection[0].Config.Image -eq $image) {
            & docker stop $id | Out-Null
            & docker rm $id | Out-Null
        } else { Write-Error 'Could not verify dedicated SQL Server container for cleanup' }
    }
}
