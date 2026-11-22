# Observe schema visibility across isolated Access ODBC connections.
$ErrorActionPreference = 'Stop'
$path = Join-Path $env:TEMP ('safesql-schema-probe-' + [guid]::NewGuid().ToString('N') + '.accdb')
$reader = $null; $waiting = $null; $writer = $null; $catalog = $null
try {
    $catalog = New-Object -ComObject ADOX.Catalog
    $catalog.Create("Provider=Microsoft.ACE.OLEDB.12.0;Data Source=$path;") | Out-Null
    $active = $catalog.ActiveConnection
    $active.Close(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($active)
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($catalog); $catalog = $null
    Add-Type -AssemblyName System.Data
    $connectionString = "Driver={Microsoft Access Driver (*.mdb, *.accdb)};DBQ=$path;"
    $reader = New-Object System.Data.Odbc.OdbcConnection($connectionString)
    $waiting = New-Object System.Data.Odbc.OdbcConnection($connectionString)
    $writer = New-Object System.Data.Odbc.OdbcConnection($connectionString)
    $reader.Open(); $waiting.Open(); $writer.Open()
    $command = $writer.CreateCommand()
    try { $command.CommandText = 'CREATE TABLE [safesql_probe] ([id] LONG PRIMARY KEY)'; [void]$command.ExecuteNonQuery() } finally { $command.Dispose() }
    $columns = @($reader.GetSchema('Columns').Rows | Where-Object { $_.TABLE_NAME -eq 'safesql_probe' })
    Write-Output ('initial_columns=' + $columns.Count)
    $command = $reader.CreateCommand()
    try { $command.CommandText = 'SELECT * FROM [safesql_probe]'; $rows = $command.ExecuteReader(); $rows.Close(); Write-Output 'initial_select=ok' }
    catch { Write-Output 'initial_select=failed' }
    finally { $command.Dispose() }
    $reader.Close(); $reader.Open()
    $columns = @($reader.GetSchema('Columns').Rows | Where-Object { $_.TABLE_NAME -eq 'safesql_probe' })
    Write-Output ('reopened_columns=' + $columns.Count)
    Start-Sleep -Seconds 8
    $columns = @($waiting.GetSchema('Columns').Rows | Where-Object { $_.TABLE_NAME -eq 'safesql_probe' })
    Write-Output ('waiting_connection_columns_after_8_seconds=' + $columns.Count)
} finally {
    foreach ($connection in @($reader, $waiting, $writer)) { if ($null -ne $connection) { $connection.Close(); $connection.Dispose() } }
    if ($null -ne $catalog) { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($catalog) }
    if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path }
}
