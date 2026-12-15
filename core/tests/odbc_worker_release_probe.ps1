# Exercise a non-test worker against a disposable Access file.
param([switch]$VerifyExcel, [string]$WorkerExe = '')
$ErrorActionPreference = 'Stop'
$root = Join-Path $env:TEMP ('safesql-worker-release-' + [guid]::NewGuid().ToString('N'))
$database = Join-Path $root 'probe.accdb'
$exe = Join-Path $root 'worker.exe'
$evidence = Join-Path $root 'comparison-evidence.xlsx'
$catalog = $null; $connection = $null
New-Item -ItemType Directory -Path $root | Out-Null
try {
    if ($WorkerExe) {
        Copy-Item -LiteralPath (Resolve-Path -LiteralPath $WorkerExe).Path -Destination $exe
    } else {
        & (Join-Path $PSScriptRoot '..\..\src-tauri\worker\build-worker.ps1') -OutputPath $exe
    }
    $bytes = [IO.File]::ReadAllBytes($exe)
    $textEven = [Text.Encoding]::Unicode.GetString($bytes, 0, $bytes.Length)
    $textOdd = [Text.Encoding]::Unicode.GetString($bytes, 1, $bytes.Length - 1)
    foreach ($marker in @('SAFESQL_WORKER_TEST_ERRORS', 'SAFESQL_WORKER_TEST_DELAY', 'SAFESQL_WORKER_TEST_CANCEL_DELAY', 'SAFESQL_WORKER_TEST_CANCEL_FAIL', 'late-stop-test')) {
        if ($textEven.Contains($marker) -or $textOdd.Contains($marker)) { throw 'Test hooks are present in release worker' }
    }
    $bytes = $null; $textEven = $null; $textOdd = $null
    $catalog = New-Object -ComObject ADOX.Catalog
    $catalog.Create("Provider=Microsoft.ACE.OLEDB.12.0;Data Source=$database;") | Out-Null
    $connection = $catalog.ActiveConnection
    $connection.Execute('CREATE TABLE items (id LONG)') | Out-Null
    for ($i = 0; $i -lt 35; $i++) { $connection.Execute("INSERT INTO items VALUES ($i)") | Out-Null }
    $connection.Execute('CREATE TABLE stage_many (id LONG)') | Out-Null
    $connection.Execute('INSERT INTO stage_many SELECT a.id FROM items AS a, items AS b, items AS c') | Out-Null
    $connection.Close()
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($connection); $connection = $null
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($catalog); $catalog = $null
    $env:SAFESQL_TEST_ODBC_WORKER = $exe
    $env:SAFESQL_TEST_ACCESS_PATH = $database
    if ($VerifyExcel) { $env:SAFESQL_TEST_EVIDENCE_XLSX = $evidence }
    cargo test -p safesql-core --features odbc-worker-experimental --locked --offline --test odbc_worker_bridge experimental_driver_streams_large_results_without_clipping -- --ignored --test-threads=1
    if ($LASTEXITCODE -ne 0) { throw 'Release worker Access test failed' }
    cargo test -p safesql-core --features odbc-worker-experimental --locked --offline --test odbc_worker_bridge access_worker_formatting_preserves_query_results -- --ignored --test-threads=1
    if ($LASTEXITCODE -ne 0) { throw 'Release worker Access formatting test failed' }
    cargo test --manifest-path src-tauri/Cargo.toml --features packaged-odbc-worker --locked --offline packaged_access_ -- --ignored --test-threads=1
    if ($LASTEXITCODE -ne 0) { throw 'Packaged worker Access test failed' }
    if ($VerifyExcel) {
        $excel = $null; $book = $null; $sheet = $null
        try {
            $excel = New-Object -ComObject Excel.Application
            $excel.Visible = $false; $excel.DisplayAlerts = $false
            $book = $excel.Workbooks.Open($evidence, 0, $true)
            $sheet = $book.Worksheets.Item('access')
            $before = -join ([int[]](0x5909,0x66F4,0x524D) | ForEach-Object { [char]$_ })
            $after = -join ([int[]](0x5909,0x66F4,0x5F8C) | ForEach-Object { [char]$_ })
            # Excel exposes colors as BGR. Current evidence has metadata, title and
            # header in rows 1–4, followed by the before/after rows in 5–6.
            $changedColor = 0xCBC9FF
            if ([string]$sheet.Cells.Item(5,3).Value2 -cne $before -or [string]$sheet.Cells.Item(6,3).Value2 -cne $after) { throw 'Excel evidence values differ' }
            if ([int]$sheet.Cells.Item(5,3).Interior.Color -ne $changedColor -or [int]$sheet.Cells.Item(6,3).Interior.Color -ne $changedColor) { throw 'Excel changed-cell colors differ' }
            if ([int]$sheet.Cells.Item(5,2).Interior.Color -eq $changedColor -or [int]$sheet.Cells.Item(6,2).Interior.Color -eq $changedColor) { throw 'Excel unchanged key has change color' }
            if (([string]$sheet.Cells.Item(1,1).Value2) -notmatch '\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}') { throw 'Excel export timestamp is missing' }
            if (-not ([string]$sheet.Cells.Item(2,1).Value2).Contains('Access')) { throw 'Excel connection header is missing' }
            Write-Output 'excel_access_evidence_values_colors_headers=ok'
        } finally {
            if ($sheet) { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($sheet) }
            if ($book) { $book.Close($false); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($book) }
            if ($excel) { $excel.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($excel) }
        }
    }
} finally {
    Remove-Item Env:SAFESQL_TEST_ODBC_WORKER -ErrorAction SilentlyContinue
    Remove-Item Env:SAFESQL_TEST_ACCESS_PATH -ErrorAction SilentlyContinue
    Remove-Item Env:SAFESQL_TEST_EVIDENCE_XLSX -ErrorAction SilentlyContinue
    if ($null -ne $connection) { if ($connection.State -ne 0) { $connection.Close() }; [void][Runtime.InteropServices.Marshal]::ReleaseComObject($connection) }
    if ($null -ne $catalog) { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($catalog) }
    foreach ($file in @($database, $exe, $evidence)) { if (Test-Path -LiteralPath $file) { Remove-Item -LiteralPath $file } }
    if (Test-Path -LiteralPath $root) {
        if ((Get-ChildItem -LiteralPath $root -Force | Measure-Object).Count -eq 0) { Remove-Item -LiteralPath $root }
        else { Write-Output ('cleanup_pending: ' + $root) }
    }
}
