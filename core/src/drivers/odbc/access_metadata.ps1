$ErrorActionPreference = 'Stop'
[Console]::InputEncoding = New-Object System.Text.UTF8Encoding($false)
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
$request = [Console]::In.ReadToEnd() | ConvertFrom-Json
$builder = New-Object System.Data.Common.DbConnectionStringBuilder
$builder['Provider'] = 'Microsoft.ACE.OLEDB.12.0'
$builder['Data Source'] = [string]$request.database
if ($null -ne $request.password -and $request.password -ne '') {
    $builder['Jet OLEDB:Database Password'] = [string]$request.password
}
$connection = New-Object -ComObject ADODB.Connection
try {
    $connection.Open($builder.ConnectionString)
    $recordset = $connection.OpenSchema(12)
    try {
        $items = @()
        while (-not $recordset.EOF) {
            $table = [string]$recordset.Fields.Item('TABLE_NAME').Value
            if ($request.mode -eq 'primary_keys' -and $table -eq $request.table -and $recordset.Fields.Item('PRIMARY_KEY').Value -eq $true) {
                $items += [pscustomobject]@{ name = [string]$recordset.Fields.Item('COLUMN_NAME').Value; position = [int]$recordset.Fields.Item('ORDINAL_POSITION').Value }
            } elseif ($request.mode -eq 'index_keys' -and $table -eq $request.table -and $recordset.Fields.Item('PRIMARY_KEY').Value -ne $true) {
                $items += [pscustomobject]@{
                    name = [string]$recordset.Fields.Item('INDEX_NAME').Value
                    column = [string]$recordset.Fields.Item('COLUMN_NAME').Value
                    position = [int]$recordset.Fields.Item('ORDINAL_POSITION').Value
                }
            } elseif ($request.mode -eq 'indexes' -and -not $table.StartsWith('MSys', [StringComparison]::OrdinalIgnoreCase)) {
                $items += [pscustomobject]@{ table = $table; name = [string]$recordset.Fields.Item('INDEX_NAME').Value }
            }
            $recordset.MoveNext()
        }
        [Console]::Out.Write((ConvertTo-Json -InputObject @($items) -Compress))
    } finally { $recordset.Close(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($recordset) }
} finally {
    if ($connection.State -ne 0) { $connection.Close() }
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($connection)
}
