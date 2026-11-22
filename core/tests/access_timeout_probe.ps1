# 専用ファイルで、有限の重いSQLに対するAccess ODBCのタイムアウトを対照比較する。
$ErrorActionPreference = 'Stop'
if ($args.Count -eq 2) {
    Add-Type -Path (Join-Path $PSScriptRoot 'access_timeout_worker.cs') -ReferencedAssemblies 'System.Data'
    [AccessTimeoutProbe]::Run($args[0], [int]$args[1])
    exit
}
$root = Join-Path $env:TEMP ('safesql-timeout-' + [guid]::NewGuid().ToString('N'))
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
    foreach ($timeout in @(1, 0)) {
        $worker = Start-Process -FilePath powershell.exe -WindowStyle Hidden -PassThru -RedirectStandardOutput $output -RedirectStandardError $errorOutput -ArgumentList @('-NoProfile','-NonInteractive','-File',('"' + $PSCommandPath + '"'),('"' + $path + '"'),$timeout)
        if (-not $worker.WaitForExit(30000)) { Stop-Process -Id $worker.Id -Force; $worker.WaitForExit(); Write-Output ("timeout_setting=$timeout;worker_timeout") }
        if (Test-Path -LiteralPath $output) { Get-Content -LiteralPath $output | ForEach-Object { "timeout_setting=$timeout;" + $_ } }
        if ((Test-Path -LiteralPath $errorOutput) -and (Get-Item -LiteralPath $errorOutput).Length -gt 0) { Write-Output 'worker_stderr_present' }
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
