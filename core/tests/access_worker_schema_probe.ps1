# Inspect only data types from a disposable Access table.
$ErrorActionPreference = 'Stop'
$root = Join-Path $env:TEMP ('safesql-worker-types-' + [guid]::NewGuid().ToString('N'))
$database = Join-Path $root 'types.accdb'
$worker = Join-Path $root 'worker.exe'
$catalog = $null; $ado = $null; $odbc = $null
New-Item -ItemType Directory -Path $root | Out-Null
try {
    & (Join-Path $PSScriptRoot '..\..\src-tauri\worker\build-worker.ps1') -OutputPath $worker
    $assembly = [Reflection.Assembly]::Load([IO.File]::ReadAllBytes($worker))
    $workerType = $assembly.GetType('SafeSqlOdbcWorker', $true)
    $method = $workerType.GetMethod('AccessStageAffinity', [Reflection.BindingFlags]'NonPublic, Static')
    $expected = @('integer', 'integer', 'integer', 'real', 'real', 'text', 'text', 'datetime', 'binary', $null, $null)
    $catalog = New-Object -ComObject ADOX.Catalog
    $catalog.Create("Provider=Microsoft.ACE.OLEDB.12.0;Data Source=$database;") | Out-Null
    $ado = $catalog.ActiveConnection
    $ado.Execute('CREATE TABLE [types] ([i] LONG, [s] SHORT, [y] YESNO, [f] SINGLE, [d] DOUBLE, [t] TEXT(80), [m] MEMO, [dt] DATETIME, [b] LONGBINARY, [money] CURRENCY, [dec] DECIMAL(28,4))') | Out-Null
    $ado.Close(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($ado); $ado = $null
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($catalog); $catalog = $null
    $odbc = New-Object System.Data.Odbc.OdbcConnection
    $odbc.ConnectionString = "Driver={Microsoft Access Driver (*.mdb, *.accdb)};DBQ=$database;"
    $odbc.Open()
    $cmd = $odbc.CreateCommand(); $cmd.CommandText = 'SELECT * FROM [types]'
    $reader = $cmd.ExecuteReader()
    try {
        $schema = $reader.GetSchemaTable()
        for ($i = 0; $i -lt $reader.FieldCount; $i++) {
            $row = $schema.Rows[$i]
            $affinity = $method.Invoke($null, [object[]]@($reader.GetDataTypeName($i), $reader.GetFieldType($i)))
            if ($affinity -cne $expected[$i]) { throw ('Unexpected staging type at column ' + $i) }
            Write-Output ('column=' + $reader.GetName($i) + ';odbc=' + $reader.GetDataTypeName($i) + ';dotnet=' + $reader.GetFieldType($i).FullName + ';stage=' + $(if ($null -eq $affinity) { 'unsupported' } else { $affinity }))
        }
        if ($null -ne $method.Invoke($null, [object[]]@('INTEGER', [string]))) { throw 'Mismatched ODBC type was accepted' }
    } finally { $reader.Dispose() }
    $col = 'IIF([dt] IS NULL, #1899-12-30#, [dt])'
    $cmd.CommandText = "SELECT [i], [s], [y], [f], [d], [t], [m], [dt], [b], [money], [dec], (CDbl($col) = CDbl(DateSerial(Year($col),Month($col),Day($col)) + TimeSerial(Hour($col),Minute($col),Second($col)))) FROM [types]"
    $reader = $cmd.ExecuteReader()
    try { for ($i = 0; $i -lt $reader.FieldCount; $i++) { Write-Output ('projection=' + $reader.GetName($i) + ';odbc=' + $reader.GetDataTypeName($i) + ';dotnet=' + $reader.GetFieldType($i).FullName) } }
    finally { $reader.Dispose(); $cmd.Dispose() }
} finally {
    if ($null -ne $odbc) { $odbc.Dispose() }
    if ($null -ne $ado) { if ($ado.State -ne 0) { $ado.Close() }; [void][Runtime.InteropServices.Marshal]::ReleaseComObject($ado) }
    if ($null -ne $catalog) { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($catalog) }
    if (Test-Path -LiteralPath $database) { Remove-Item -LiteralPath $database }
    if (Test-Path -LiteralPath $worker) { Remove-Item -LiteralPath $worker }
    if (Test-Path -LiteralPath $root) { Remove-Item -LiteralPath $root }
}
