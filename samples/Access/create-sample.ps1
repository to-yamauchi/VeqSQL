# Create a new synthetic Access sample. Existing files are never overwritten.
param([string]$OutputPath = (Join-Path $PSScriptRoot 'VeqSQL_Sample.accdb'))
$ErrorActionPreference = 'Stop'
$samplePath = [System.IO.Path]::GetFullPath($OutputPath)
if (Test-Path -LiteralPath $samplePath) { throw 'Sample destination already exists. Use a new output path.' }
$sampleDirectory = [System.IO.Path]::GetDirectoryName($samplePath)
if (-not (Test-Path -LiteralPath $sampleDirectory -PathType Container)) { throw 'Sample destination directory does not exist.' }
$catalog = $null
$adoConnection = $null
$connection = $null
try {
    $builder = New-Object System.Data.OleDb.OleDbConnectionStringBuilder
    $builder.Provider = 'Microsoft.ACE.OLEDB.12.0'
    $builder['Data Source'] = $samplePath
    $catalog = New-Object -ComObject ADOX.Catalog
    $catalog.Create($builder.ConnectionString) | Out-Null
    $adoConnection = $catalog.ActiveConnection
    $adoConnection.Close()
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($adoConnection); $adoConnection = $null
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($catalog); $catalog = $null
    $connection = New-Object System.Data.OleDb.OleDbConnection($builder.ConnectionString)
    $connection.Open()
    $seed = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'seed.sql') -Raw -Encoding UTF8
    foreach ($statement in ($seed -split ';')) {
        if (-not $statement.Trim()) { continue }
        $command = $connection.CreateCommand()
        try { $command.CommandText = $statement; [void]$command.ExecuteNonQuery() }
        finally { $command.Dispose() }
    }
    $counts = [ordered]@{}
    foreach ($table in @('Customers', 'Products', 'Orders', 'OrderLines', 'TestValues', 'OrderSummary')) {
        $command = $connection.CreateCommand()
        try { $command.CommandText = "SELECT COUNT(*) FROM [$table]"; $counts[$table] = [int]$command.ExecuteScalar() }
        finally { $command.Dispose() }
    }
    if ($counts.Customers -ne 3 -or $counts.Products -ne 4 -or $counts.Orders -ne 3 -or $counts.OrderLines -ne 6 -or $counts.TestValues -ne 3 -or $counts.OrderSummary -ne 3) { throw 'Unexpected sample row counts.' }
    [pscustomobject]@{Path=$samplePath;Rows=$counts} | ConvertTo-Json
} finally {
    if ($null -ne $connection) { $connection.Dispose() }
    if ($null -ne $adoConnection) { $adoConnection.Close(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($adoConnection) }
    if ($null -ne $catalog) { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($catalog) }
}
