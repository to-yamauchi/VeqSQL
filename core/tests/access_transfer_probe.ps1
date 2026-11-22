# Tauri Access integration tests use a dedicated database.
param([string]$TestFilter = 'access_results_survive_chunk_transfer_and_excel_export')
$ErrorActionPreference = 'Stop'
$root = Join-Path $env:TEMP ('safesql-transfer-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $root | Out-Null
$path = Join-Path $root 'probe.accdb'
$catalog = $null
$connection = $null
try {
    $catalog = New-Object -ComObject ADOX.Catalog
    $catalog.Create("Provider=Microsoft.ACE.OLEDB.12.0;Data Source=$path;") | Out-Null
    $connection = $catalog.ActiveConnection
    $connection.Close()
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($connection); $connection = $null
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($catalog); $catalog = $null
    $env:SAFESQL_TEST_ACCESS_PATH = $path
    cargo test --manifest-path src-tauri/Cargo.toml --locked --offline -- $TestFilter --ignored --nocapture
    if ($LASTEXITCODE -ne 0) { throw 'Access transfer test failed' }
} finally {
    Remove-Item Env:SAFESQL_TEST_ACCESS_PATH -ErrorAction SilentlyContinue
    if ($null -ne $connection) { if ($connection.State -ne 0) { $connection.Close() }; [void][Runtime.InteropServices.Marshal]::ReleaseComObject($connection) }
    if ($null -ne $catalog) { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($catalog) }
    if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path }
    if (Test-Path -LiteralPath $root) { Remove-Item -LiteralPath $root }
}
