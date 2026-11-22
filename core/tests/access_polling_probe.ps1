# 専用ファイルのみを使い、ODBCのポーリング実行可否を診断する。
$ErrorActionPreference = 'Stop'
$root = Join-Path $env:TEMP ('safesql-polling-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $root | Out-Null
$path = Join-Path $root 'probe.accdb'
$catalog = $null
$connection = $null
try {
    $catalog = New-Object -ComObject ADOX.Catalog
    $catalog.Create("Provider=Microsoft.ACE.OLEDB.12.0;Data Source=$path;") | Out-Null
    $connection = $catalog.ActiveConnection
    $connection.Execute('CREATE TABLE items (id LONG)') | Out-Null
    for ($i = 0; $i -lt 35; $i++) { $connection.Execute("INSERT INTO items VALUES ($i)") | Out-Null }
    $connection.Close()
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($connection); $connection = $null
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($catalog); $catalog = $null
    $env:SAFESQL_TEST_ACCESS_PATH = $path
    cargo run -p safesql-core --example access_polling_probe --features odbc --offline --locked
    if ($LASTEXITCODE -ne 0) { throw 'Polling diagnostic failed' }
} finally {
    Remove-Item Env:SAFESQL_TEST_ACCESS_PATH -ErrorAction SilentlyContinue
    if ($null -ne $connection) { if ($connection.State -ne 0) { $connection.Close() }; [void][Runtime.InteropServices.Marshal]::ReleaseComObject($connection) }
    if ($null -ne $catalog) { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($catalog) }
    if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path }
    if (Test-Path -LiteralPath $root) { Remove-Item -LiteralPath $root }
}
