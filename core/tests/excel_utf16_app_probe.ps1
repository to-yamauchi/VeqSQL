# Opens only a freshly created, dedicated workbook in a separate Excel instance.
$ErrorActionPreference = 'Stop'
$fixture = Join-Path $env:TEMP ('safesql-excel-utf16-' + [guid]::NewGuid().ToString('N') + '.xlsx')
$excel = $null
$book = $null
$sheet = $null
$created = $false
try {
    cargo run -p safesql-core --all-features --locked --offline --example excel_utf16_probe -- $fixture
    if ($LASTEXITCODE -ne 0) { throw 'Could not create the dedicated workbook' }
    $created = $true
    $excel = New-Object -ComObject Excel.Application
    $excel.Visible = $false
    $excel.DisplayAlerts = $false
    $book = $excel.Workbooks.Open($fixture, 0, $true)
    $sheet = $book.Worksheets.Item(1)
    $smile = [char]::ConvertFromUtf32(0x1F600)
    $suffix = -join ([int[]](0x2026,0x28,0x5207,0x308A,0x8A70,0x3081,0x29) | ForEach-Object { [char]$_ })
    $boundary = ($smile * 16383) + 'a'
    $name = [string]$sheet.Name
    if ($name.Length -gt 31) { throw 'Excel worksheet name exceeds UTF-16 limit' }
    if (-not ([string]$sheet.Cells.Item(1,1).Value2).Contains($suffix.Substring(2,4))) { throw 'Excel warning is missing' }
    if (([string]$sheet.Cells.Item(3,1).Value2) -cne $boundary) { throw 'Excel boundary value differs' }
    $clipped = [string]$sheet.Cells.Item(4,1).Value2
    if ($clipped.Length -gt 32767 -or -not $clipped.EndsWith($suffix)) { throw 'Excel clipped value is invalid' }
    if ($clipped -cne (($smile * 16380) + $suffix)) { throw 'Excel clipped value differs' }
    Write-Output 'excel_utf16_values_and_warning=ok'
} finally {
    if ($sheet) { [void][System.Runtime.InteropServices.Marshal]::ReleaseComObject($sheet) }
    if ($book) { $book.Close($false); [void][System.Runtime.InteropServices.Marshal]::ReleaseComObject($book) }
    if ($excel) { $excel.Quit(); [void][System.Runtime.InteropServices.Marshal]::ReleaseComObject($excel) }
    if ($created -and (Test-Path -LiteralPath $fixture)) { Remove-Item -LiteralPath $fixture }
}
