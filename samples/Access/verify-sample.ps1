param([string]$SamplePath = (Join-Path $PSScriptRoot 'VeqSQL_Sample.accdb'))
$ErrorActionPreference = 'Stop'
$path = [System.IO.Path]::GetFullPath($SamplePath)
if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw 'Sample file does not exist.' }
$builder = New-Object System.Data.Odbc.OdbcConnectionStringBuilder
$builder['Driver'] = 'Microsoft Access Driver (*.mdb, *.accdb)'
$builder['DBQ'] = $path
$connection = New-Object System.Data.Odbc.OdbcConnection($builder.ConnectionString)
try {
    $connection.Open()
    $command = $connection.CreateCommand()
    try {
        $command.CommandText = 'SELECT [TotalAmount] FROM [OrderSummary] ORDER BY [OrderID]'
        $reader = $command.ExecuteReader()
        $totals = @()
        try { while ($reader.Read()) { $totals += $reader.GetDecimal(0) } } finally { $reader.Dispose() }
        if ($totals.Count -ne 3 -or $totals[0] -ne [decimal]7201 -or $totals[1] -ne [decimal]10601.50 -or $totals[2] -ne [decimal]3051.25) { throw 'Unexpected order totals.' }
        $command.CommandText = 'SELECT [CustomerName] FROM [Customers] WHERE [CustomerID]=1'
        if ($command.ExecuteScalar() -ne 'サンプル商事') { throw 'Unicode mismatch.' }
        $command.CommandText = 'SELECT [DecimalValue] FROM [TestValues] WHERE [ID]=1'
        if ($command.ExecuteScalar() -ne [decimal]::Parse('12345678901234567890.1234', [System.Globalization.CultureInfo]::InvariantCulture)) { throw 'Decimal mismatch.' }
        $command.CommandText = 'SELECT [NullableText] FROM [TestValues] WHERE [ID]=2'
        if ($command.ExecuteScalar() -isnot [System.DBNull]) { throw 'NULL mismatch.' }
        $command.CommandText = 'SELECT [City] FROM [Customers] WHERE [CustomerID]=1'
        $originalCity = $command.ExecuteScalar()
        $transaction = $connection.BeginTransaction()
        try {
            $command.Transaction = $transaction
            $command.CommandText = "UPDATE [Customers] SET [City]='更新テスト' WHERE [CustomerID]=1"
            if ($command.ExecuteNonQuery() -ne 1) { throw 'Update affected rows mismatch.' }
            $command.CommandText = 'SELECT [City] FROM [Customers] WHERE [CustomerID]=1'
            if ($command.ExecuteScalar() -ne '更新テスト') { throw 'Update mismatch.' }
        } finally {
            $transaction.Rollback()
            $transaction.Dispose()
            $command.Transaction = $null
        }
        if ($command.ExecuteScalar() -ne $originalCity) { throw 'Rollback mismatch.' }
        [pscustomobject]@{Path=$path;OrderTotals=$totals;Unicode=$true;Decimal=$true;Null=$true;UpdateRollback=$true} | ConvertTo-Json
    } finally { $command.Dispose() }
} finally { $connection.Dispose() }
