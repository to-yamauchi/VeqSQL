# 専用ファイルと別プロセスでAccess ODBCのCancelを測定する。
$ErrorActionPreference = 'Stop'
if ($args.Count -eq 1) {
    Add-Type -Path (Join-Path $PSScriptRoot 'access_cancel_worker.cs') -ReferencedAssemblies 'System.Data'
    [AccessCancelProbe]::Run($args[0])
    exit
}
$root = Join-Path $env:TEMP ('safesql-cancel-' + [guid]::NewGuid().ToString('N'))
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
    for ($i = 0; $i -lt 50; $i++) { $connection.Execute("INSERT INTO items VALUES ($i)") | Out-Null }
    $connection.Close()
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($connection); $connection = $null
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($catalog); $catalog = $null
    $worker = Start-Process -FilePath powershell.exe -WindowStyle Hidden -PassThru -RedirectStandardOutput $output -RedirectStandardError $errorOutput -ArgumentList @('-NoProfile','-NonInteractive','-File',('"' + $PSCommandPath + '"'),('"' + $path + '"'))
    if (-not $worker.WaitForExit(15000)) { Stop-Process -Id $worker.Id -Force; $worker.WaitForExit(); Write-Output 'worker_timeout' }
    if (Test-Path -LiteralPath $output) { Get-Content -LiteralPath $output }
    if (Test-Path -LiteralPath $errorOutput) { Get-Content -LiteralPath $errorOutput }
} finally {
    if ($null -ne $connection) { if ($connection.State -ne 0) { $connection.Close() }; [void][Runtime.InteropServices.Marshal]::ReleaseComObject($connection) }
    if ($null -ne $catalog) { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($catalog) }
    foreach ($file in @($path, $output, $errorOutput)) { if (Test-Path -LiteralPath $file) { Remove-Item -LiteralPath $file -Force } }
    if (Test-Path -LiteralPath $root) {
        if ((Get-ChildItem -LiteralPath $root -Force | Measure-Object).Count -eq 0) { Remove-Item -LiteralPath $root -Force }
        else { Write-Output ("cleanup_pending: " + $root) }
    }
}
