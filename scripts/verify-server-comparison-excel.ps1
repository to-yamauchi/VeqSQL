param([Parameter(Mandatory=$true)][string[]]$ResultDirectories)
$ErrorActionPreference = 'Stop'
$excel = $null
try {
    $excel = New-Object -ComObject Excel.Application
    $excel.Visible = $false
    $excel.DisplayAlerts = $false
    foreach ($directory in $ResultDirectories) {
        $root = (Resolve-Path -LiteralPath $directory).Path
        $observed = Get-Content -LiteralPath (Join-Path $root 'comparison-observed.json') -Raw -Encoding UTF8 | ConvertFrom-Json
        foreach ($variant in @('separate','combined')) {
            $book = $null
            try {
                $file = Join-Path $root "comparison-$variant.xlsx"
                $book = $excel.Workbooks.Open($file, 0, $true)
                for ($index = 0; $index -lt 2; $index++) {
                    $sheet = $null; $used = $null
                    try {
                        $sheetIndex = if ($variant -eq 'separate') { $index + 1 } else { 1 }
                        $sheet = $book.Worksheets.Item($sheetIndex)
                        $used = $sheet.UsedRange
                        $pair = $observed.pairs[$index]
                        $values = @([string]$pair.before.rows[0][1].v,[string]$pair.after.rows[0][1].v)
                        foreach ($expected in $values) {
                            $matches = 0
                            for ($row = 1; $row -le $used.Rows.Count; $row++) {
                                for ($col = 1; $col -le $used.Columns.Count; $col++) {
                                    $cell = $sheet.Cells.Item($row,$col)
                                    try {
                                        if ([string]$cell.Value2 -ceq $expected -and [int]$cell.Interior.Color -eq 0xCBC9FF) { $matches++ }
                                    } finally { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($cell) }
                                }
                            }
                            if ($matches -eq 0) { throw "Missing changed value/color in $file, pair $index" }
                        }
                    } finally {
                        if ($used) { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($used) }
                        if ($sheet) { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($sheet) }
                    }
                }
                Write-Output "PASS $root $variant Excel changed values and colors"
            } finally {
                if ($book) { $book.Close($false); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($book) }
            }
        }
    }
} finally {
    if ($excel) { $excel.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($excel) }
}
