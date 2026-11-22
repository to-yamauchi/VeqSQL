# 専用ファイルと隔離プロセスで重い SELECT の Cancel を対照比較する。
$ErrorActionPreference = 'Stop'
if ($args.Count -eq 2) {
    Add-Type -Path (Join-Path $PSScriptRoot 'access_heavy_cancel_worker.cs') -ReferencedAssemblies 'System.Data'
    [AccessHeavyCancelProbe]::Run($args[0], ($args[1] -eq 'cancel'))
    exit
}
$root = Join-Path $env:TEMP ('safesql-heavy-cancel-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $root | Out-Null
$path = Join-Path $root 'probe.accdb'
$output = Join-Path $root 'output.txt'
$errorOutput = Join-Path $root 'error.txt'
$catalog = $null
$connection = $null
try {
    $catalog = New-Object -ComObject ADOX.Catalog
    $catalog.Create("Provider=Microsoft.ACE.OLEDB.12.0;Data Source=$path;") | Out-Null
    $connection = $catalog.ActiveConnection
    $connection.Execute('CREATE TABLE items (id LONG)') | Out-Null
    for ($i = 0; $i -lt 35; $i++) { $connection.Execute("INSERT INTO items VALUES ($i)") | Out-Null }
    $connection.Close()
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($connection); $connection = $null
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($catalog); $catalog = $null
    foreach ($mode in @('cancel', 'baseline')) {
        $worker = Start-Process -FilePath powershell.exe -WindowStyle Hidden -PassThru -RedirectStandardOutput $output -RedirectStandardError $errorOutput -ArgumentList @('-NoProfile','-NonInteractive','-File',('"' + $PSCommandPath + '"'),('"' + $path + '"'),$mode)
        if (-not $worker.WaitForExit(30000)) { Stop-Process -Id $worker.Id -Force; $worker.WaitForExit(); Write-Output ($mode + ':worker_timeout') }
        if (Test-Path -LiteralPath $output) { Get-Content -LiteralPath $output | ForEach-Object { $mode + ':' + $_ } }
        if ((Test-Path -LiteralPath $errorOutput) -and (Get-Item -LiteralPath $errorOutput).Length -gt 0) { Write-Output ($mode + ':worker_stderr_present') }
    }
} finally {
    if ($null -ne $connection) { if ($connection.State -ne 0) { $connection.Close() }; [void][Runtime.InteropServices.Marshal]::ReleaseComObject($connection) }
    if ($null -ne $catalog) { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($catalog) }
    foreach ($file in @($path, $output, $errorOutput)) { if (Test-Path -LiteralPath $file) { Remove-Item -LiteralPath $file -Force } }
    if (Test-Path -LiteralPath $root) {
        if ((Get-ChildItem -LiteralPath $root -Force | Measure-Object).Count -eq 0) { Remove-Item -LiteralPath $root -Force }
        else { Write-Output ("cleanup_pending: " + $root) }
    }
}
