# Build a preview installer with the x64 ODBC worker. This does not install it.
$ErrorActionPreference = 'Stop'
$workerFile = Join-Path $PSScriptRoot 'src-tauri\worker\VeqSqlOdbcWorker.exe'
$created = $false
if (Test-Path -LiteralPath $workerFile) { throw 'Worker build destination already exists; it will not be overwritten' }
try {
    & (Join-Path $PSScriptRoot 'src-tauri\worker\build-worker.ps1') -OutputPath $workerFile
    $created = $true
    Push-Location $PSScriptRoot
    try {
        & cargo test -p safesql-core --all-features --locked --offline --lib
        if ($LASTEXITCODE -ne 0) { throw 'Core tests failed' }
        & node --test ui/tests/*.test.cjs
        if ($LASTEXITCODE -ne 0) { throw 'UI tests failed' }
        & cargo test --manifest-path src-tauri/Cargo.toml --features packaged-odbc-worker --locked --offline
        if ($LASTEXITCODE -ne 0) { throw 'App tests failed' }
        Push-Location (Join-Path $PSScriptRoot 'src-tauri')
        try {
            & cargo tauri build --features packaged-odbc-worker --config tauri.worker.conf.json --bundles nsis -- --locked --offline
            if ($LASTEXITCODE -ne 0) { throw 'Preview installer build failed' }
        } finally { Pop-Location }
    } finally { Pop-Location }
} finally {
    if ($created -and (Test-Path -LiteralPath $workerFile)) { Remove-Item -LiteralPath $workerFile }
}
