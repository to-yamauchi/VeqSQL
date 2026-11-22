# Creates isolated Access databases for the ignored ODBC integration tests.
param([string]$TestFilter = '')
$ErrorActionPreference = 'Stop'
$testRoot = Join-Path $env:TEMP ('safesql-regression-' + [guid]::NewGuid().ToString('N'))
$regular = Join-Path $testRoot 'regular.accdb'
$protected = Join-Path $testRoot 'protected.accdb'
$catalog = $null
$connection = $null
$engine = $null
$database = $null
New-Item -ItemType Directory -Path $testRoot | Out-Null
try {
    foreach ($path in @($regular, $protected)) {
        $catalog = New-Object -ComObject ADOX.Catalog
        $catalog.Create("Provider=Microsoft.ACE.OLEDB.12.0;Data Source=$path;") | Out-Null
        $connection = $catalog.ActiveConnection
        $connection.Close()
        [void][Runtime.InteropServices.Marshal]::ReleaseComObject($connection); $connection = $null
        [void][Runtime.InteropServices.Marshal]::ReleaseComObject($catalog); $catalog = $null
    }
    $number = [string]::Concat([char]0x756a, [char]0x53f7)
    $name = [string]::Concat([char]0x540d, [char]0x524d)
    $connection = New-Object -ComObject ADODB.Connection
    $connection.Open("Provider=Microsoft.ACE.OLEDB.12.0;Data Source=$regular;")
    $connection.Execute("CREATE TABLE [safesql_view_source] ([$number] LONG, [$name] TEXT(80))") | Out-Null
    $connection.Execute("CREATE VIEW [safesql_acceptance_view] AS SELECT [$number], [$name] FROM [safesql_view_source]") | Out-Null
    $connection.Execute('CREATE TABLE [safesql_precise] (amount DECIMAL(28,4))') | Out-Null
    $connection.Execute('INSERT INTO [safesql_precise] (amount) VALUES (12345678901234567890.1234)') | Out-Null
    $connection.Close()
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($connection); $connection = $null
    $env:SAFESQL_TEST_ACCESS_PASSWORD = [guid]::NewGuid().ToString('N').Substring(0,12)
    $engine = New-Object -ComObject DAO.DBEngine.120
    $database = $engine.OpenDatabase($protected, $true, $false)
    $database.NewPassword('', $env:SAFESQL_TEST_ACCESS_PASSWORD)
    $database.Close()
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($database); $database = $null
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($engine); $engine = $null
    $env:SAFESQL_TEST_ACCESS_PATH = $regular
    $env:SAFESQL_TEST_ACCESS_PROTECTED_PATH = $protected
    if ($TestFilter) {
        cargo test -p safesql-core --features odbc --test odbc --offline -- $TestFilter --ignored --test-threads=1 --nocapture
    } else {
        cargo test -p safesql-core --features odbc --test odbc --offline -- --ignored --test-threads=1 --skip access_empty_database_omits_indexes_folder
    }
    if ($LASTEXITCODE -ne 0) { throw 'Access regression tests failed' }
} finally {
    Remove-Item Env:SAFESQL_TEST_ACCESS_PASSWORD -ErrorAction SilentlyContinue
    Remove-Item Env:SAFESQL_TEST_ACCESS_PATH -ErrorAction SilentlyContinue
    Remove-Item Env:SAFESQL_TEST_ACCESS_PROTECTED_PATH -ErrorAction SilentlyContinue
    if ($null -ne $database) { $database.Close(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($database) }
    if ($null -ne $engine) { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($engine) }
    if ($null -ne $connection) { if ($connection.State -ne 0) { $connection.Close() }; [void][Runtime.InteropServices.Marshal]::ReleaseComObject($connection) }
    if ($null -ne $catalog) { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($catalog) }
    foreach ($path in @($regular, $protected)) { if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path } }
    if (Test-Path -LiteralPath $testRoot) { Remove-Item -LiteralPath $testRoot }
}
