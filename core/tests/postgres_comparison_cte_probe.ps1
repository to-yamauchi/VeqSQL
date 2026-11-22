# Dedicated container only; never print the temporary database password.
$ErrorActionPreference = 'Stop'
$container = 'safesql-postgres-compare-cte-20261121'
$image = 'postgres:15.15-bookworm'
$id = $null
try {
    if ((& docker ps -a --filter "name=^/${container}$" --format '{{.Names}}') -contains $container) { throw 'Dedicated container name is in use' }
    $secret = 'T' + [guid]::NewGuid().ToString('N')
    $env:POSTGRES_PASSWORD = $secret
    $id = (& docker run -d --name $container --label safesql.test=postgres-comparison-cte --memory 512m -e POSTGRES_PASSWORD -e POSTGRES_USER=safesql_test -e POSTGRES_DB=safesql_test -p 127.0.0.1:15432:5432 $image).Trim()
    if ($LASTEXITCODE -ne 0 -or $id -notmatch '^[a-f0-9]{64}$') { throw 'Could not start dedicated PostgreSQL container' }
    $ready = $false
    for ($i=0; $i -lt 120; $i++) {
        & docker exec $id pg_isready -U safesql_test -d safesql_test 2>$null | Out-Null
        if ($LASTEXITCODE -eq 0) { $ready = $true; break }
        Start-Sleep -Seconds 1
    }
    if (-not $ready) { throw 'Dedicated PostgreSQL did not become ready' }
    $env:SAFESQL_TEST_PG_URL = "postgres://safesql_test:${secret}@127.0.0.1:15432/safesql_test"
    cargo test -p safesql-core --all-features --locked --offline --test postgres comparison_with_select_preserves_transaction_and_refuses_write_cte -- --ignored --test-threads=1
    if ($LASTEXITCODE -ne 0) { throw 'Dedicated PostgreSQL comparison test failed' }
} finally {
    Remove-Item Env:POSTGRES_PASSWORD,Env:SAFESQL_TEST_PG_URL -ErrorAction SilentlyContinue
    $secret = $null
    if ($id -match '^[a-f0-9]{64}$') {
        $inspection = & docker inspect $id | ConvertFrom-Json
        if ($LASTEXITCODE -eq 0 -and $inspection[0].Id -eq $id -and $inspection[0].Config.Labels.'safesql.test' -eq 'postgres-comparison-cte' -and $inspection[0].Config.Image -eq $image) {
            & docker stop $id | Out-Null
            & docker rm $id | Out-Null
        } else { Write-Error 'Could not verify dedicated PostgreSQL container for cleanup' }
    }
}
