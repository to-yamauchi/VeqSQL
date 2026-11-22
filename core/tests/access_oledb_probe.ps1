# 専用の一時AccessファイルでOLE DBのメタデータと排他ロックを検証する。
# Windowsの64bit Access ODBC、ACE OLE DB、DAOが必要。利用者のDBは開かない。
$ErrorActionPreference = 'Stop'
$testFile = Join-Path $env:TEMP ('safesql-oledb-probe-' + [Guid]::NewGuid().ToString('N') + '.accdb')
$catalog = $null
$ado = $null
$odbc = $null
$tx = $null
$engine = $null
$database = $null
try {
    $catalog = New-Object -ComObject ADOX.Catalog
    $catalog.Create("Provider=Microsoft.ACE.OLEDB.12.0;Data Source=$testFile;") | Out-Null
    $active = $catalog.ActiveConnection
    $active.Close()
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($active)
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($catalog)
    $catalog = $null

    $ado = New-Object -ComObject ADODB.Connection
    $ado.Open("Provider=Microsoft.ACE.OLEDB.12.0;Data Source=$testFile;")
    $ado.Execute('CREATE TABLE [safesql;試験] ([番号] LONG NOT NULL, [識別] LONG NOT NULL, [別] LONG, CONSTRAINT [safesql_pk] PRIMARY KEY ([番号], [識別]))') | Out-Null
    $ado.Execute('CREATE UNIQUE INDEX [safesql_uq] ON [safesql;試験] ([別])') | Out-Null

    Add-Type -AssemblyName System.Data
    $odbc = New-Object System.Data.Odbc.OdbcConnection
    $odbc.ConnectionString = "Driver={Microsoft Access Driver (*.mdb, *.accdb)};DBQ=$testFile;"
    $odbc.Open()
    $tx = $odbc.BeginTransaction()
    $command = $odbc.CreateCommand()
    try {
        $command.Transaction = $tx
        $command.CommandText = 'INSERT INTO [safesql;試験] ([番号],[識別],[別]) VALUES (1,2,3)'
        [void]$command.ExecuteNonQuery()
    } finally { $command.Dispose() }

    $rs = $ado.OpenSchema(12)
    try {
        $rows = @()
        while (-not $rs.EOF) {
            if ($rs.Fields.Item('TABLE_NAME').Value -eq 'safesql;試験') {
                $rows += [pscustomobject]@{
                    Name = $rs.Fields.Item('INDEX_NAME').Value
                    Column = $rs.Fields.Item('COLUMN_NAME').Value
                    Primary = $rs.Fields.Item('PRIMARY_KEY').Value
                    Position = $rs.Fields.Item('ORDINAL_POSITION').Value
                }
            }
            $rs.MoveNext()
        }
    } finally { $rs.Close(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($rs) }
    $primary = @($rows | Where-Object Primary | Sort-Object Position)
    $unique = @($rows | Where-Object { $_.Name -eq 'safesql_uq' -and -not $_.Primary })
    if ($primary.Count -ne 2 -or $primary[0].Column -ne '番号' -or $primary[1].Column -ne '識別' -or $unique.Count -ne 1 -or $unique[0].Column -ne '別') {
        throw '複合主キーと一意インデックスの区別に失敗しました。'
    }
    $tx.Rollback(); $tx.Dispose(); $tx = $null
    $odbc.Close(); $odbc.Dispose(); $odbc = $null
    $ado.Close(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($ado); $ado = $null

    $engine = New-Object -ComObject DAO.DBEngine.120
    $database = $engine.OpenDatabase($testFile, $true, $false)
    $ado = New-Object -ComObject ADODB.Connection
    $opened = $false
    try { $ado.Open("Provider=Microsoft.ACE.OLEDB.12.0;Data Source=$testFile;"); $opened = $true } catch { }
    if ($opened) { throw '排他ロック中に補助接続が成功しました。' }
    Write-Output 'OLE DB metadata: composite primary key and separate unique index verified'
    Write-Output 'OLE DB auxiliary connection: unavailable under exclusive lock'
} finally {
    if ($null -ne $tx) { try { $tx.Rollback() } catch { }; $tx.Dispose() }
    if ($null -ne $odbc) { $odbc.Close(); $odbc.Dispose() }
    if ($null -ne $ado) { if ($ado.State -ne 0) { $ado.Close() }; [void][Runtime.InteropServices.Marshal]::ReleaseComObject($ado) }
    if ($null -ne $database) { $database.Close(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($database) }
    if ($null -ne $engine) { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($engine) }
    if ($null -ne $catalog) { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($catalog) }
    if (Test-Path -LiteralPath $testFile) { Remove-Item -LiteralPath $testFile }
}
