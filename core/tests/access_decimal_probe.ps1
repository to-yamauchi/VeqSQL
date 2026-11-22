# 専用Accessファイルでのdecimal式の診断。秘密情報は使用しない。
$ErrorActionPreference = 'Stop'
$path = Join-Path $env:TEMP ('safesql-decimal-' + [guid]::NewGuid().ToString('N') + '.accdb')
$catalog = New-Object -ComObject ADOX.Catalog
$connection = $null
try {
    $catalog.Create("Provider=Microsoft.ACE.OLEDB.12.0;Data Source=$path;") | Out-Null
    $connection = $catalog.ActiveConnection
    try {
        $connection.Execute('CREATE TABLE t (amount DECIMAL(28,4))') | Out-Null
        $connection.Execute('INSERT INTO t (amount) VALUES (12345678901234567890.1234)') | Out-Null
        $record = $connection.Execute('SELECT amount FROM t')
        Write-Output ('VALUE=' + $record.Fields.Item(0).Value)
        $record.Close()
    } catch { Write-Output $_.Exception.Message }
} finally {
    if ($null -ne $connection) { $connection.Close(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($connection) }
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($catalog)
    if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path }
}
