# Oracleサーバーを使用せず、待ち受けのないlocalhostへのODBC接続を時間制限付きで調べる。
$ErrorActionPreference = 'Stop'
if ($args.Count -eq 1 -and $args[0] -match '^\d+$') {
    $client = 'D:\SafeSQL-oracle-client-20261120\instantclient_23_26'
    $env:PATH = "$client;$env:PATH"
    $dummySecret = [guid]::NewGuid().ToString('N')
    $connection = New-Object System.Data.Odbc.OdbcConnection
    $dbq = if ($env:SAFESQL_ORACLE_PROBE_ALIAS -eq '1') { 'SAFESQL_PROBE' } else { "//127.0.0.1:$($args[0])/FREEPDB1" }
    $driver = if ($env:SAFESQL_ORACLE_PROBE_DIRECT -eq '1') { Join-Path $client 'sqora32.dll' } else { 'Oracle in instantclient_23_26' }
    $connection.ConnectionString = "Driver={$driver};Dbq=$dbq;Uid=safesql_probe;Pwd=$dummySecret;"
    if ($env:SAFESQL_ORACLE_PROBE_NO_EXTRA -ne '1') { $connection.ConnectionString += 'Connection Timeout=5;' }
    $clock = [System.Diagnostics.Stopwatch]::StartNew()
    try {
        Write-Output 'phase=opening_odbc_connection'
        $connection.Open()
        Write-Output ('unexpected_connection;elapsed_ms=' + $clock.ElapsedMilliseconds)
    } catch [System.Data.Odbc.OdbcException] {
        $state = if ($_.Exception.Errors.Count) { $_.Exception.Errors[0].SQLState } else { 'unknown' }
        Write-Output ('odbc_error:' + $state + ';elapsed_ms=' + $clock.ElapsedMilliseconds)
    } catch {
        Write-Output ('error:' + $_.Exception.GetType().Name + ';elapsed_ms=' + $clock.ElapsedMilliseconds)
    } finally {
        $connection.Dispose()
    }
    exit
}
$listener = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, 0)
$listener.Start()
$port = $listener.LocalEndpoint.Port
$observeNetwork = $args -contains '--listen'
$cleanNet = $args -contains '--clean-net'
$useAlias = $args -contains '--alias'
$cleanPath = $args -contains '--clean-path'
$noExtra = $args -contains '--no-extra'
$directDriver = $args -contains '--direct-driver'
if (-not $observeNetwork) { $listener.Stop() }
$root = Join-Path $env:TEMP ('safesql-oracle-driver-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $root | Out-Null
$output = Join-Path $root 'output.txt'
$errorOutput = Join-Path $root 'error.txt'
$netConfig = Join-Path $root 'sqlnet.ora'
$tnsConfig = Join-Path $root 'tnsnames.ora'
try {
    if ($cleanPath) { $env:PATH = "$env:SystemRoot\System32;$env:SystemRoot;$env:SystemRoot\System32\Wbem" }
    if ($noExtra) { $env:SAFESQL_ORACLE_PROBE_NO_EXTRA = '1' }
    if ($directDriver) { $env:SAFESQL_ORACLE_PROBE_DIRECT = '1' }
    if ($cleanNet -or $useAlias) {
        $naming = if ($useAlias) { 'NAMES.DIRECTORY_PATH=(TNSNAMES)' } else { 'NAMES.DIRECTORY_PATH=(EZCONNECT)' }
        Set-Content -LiteralPath $netConfig -Encoding ASCII -Value @('SQLNET.AUTHENTICATION_SERVICES=(NONE)', $naming)
        $env:TNS_ADMIN = $root
    }
    if ($useAlias) {
        Set-Content -LiteralPath $tnsConfig -Encoding ASCII -Value "SAFESQL_PROBE=(DESCRIPTION=(ADDRESS=(PROTOCOL=TCP)(HOST=127.0.0.1)(PORT=$port))(CONNECT_DATA=(SERVICE_NAME=FREEPDB1)))"
        $env:SAFESQL_ORACLE_PROBE_ALIAS = '1'
    }
    $worker = Start-Process -FilePath powershell.exe -WindowStyle Hidden -PassThru -RedirectStandardOutput $output -RedirectStandardError $errorOutput -ArgumentList @('-NoProfile','-NonInteractive','-File',('"' + $PSCommandPath + '"'),$port)
    $reachedListener = $false
    $modulesReported = $false
    $clock = [System.Diagnostics.Stopwatch]::StartNew()
    do {
        if ($observeNetwork -and $listener.Pending()) { $reachedListener = $true }
        $exited = $worker.WaitForExit(250)
        if (-not $exited -and -not $modulesReported -and $clock.ElapsedMilliseconds -ge 5000) {
            try {
                $modules = @((Get-Process -Id $worker.Id -Module -ErrorAction Stop) | Where-Object { $_.FileName -like 'D:\SafeSQL-oracle-client-20261120\instantclient_23_26\*' } | Select-Object -ExpandProperty ModuleName)
                Write-Output ('oracle_modules=' + (($modules | Sort-Object -Unique) -join ','))
            } catch { Write-Output 'oracle_modules_unavailable' }
            $modulesReported = $true
        }
    } while (-not $exited -and $clock.ElapsedMilliseconds -lt 20000)
    if (-not $exited) {
        Stop-Process -Id $worker.Id -Force
        $worker.WaitForExit()
        Write-Output 'worker_timeout_after_20s'
    }
    if ($observeNetwork) { Write-Output ('local_tcp_attempt=' + $reachedListener) }
    if (Test-Path -LiteralPath $output) { Get-Content -LiteralPath $output }
    # 標準エラーの原文には認証情報が混じり得るため出力しない。
    if ((Test-Path -LiteralPath $errorOutput) -and (Get-Item -LiteralPath $errorOutput).Length -gt 0) { Write-Output 'worker_stderr_present' }
} finally {
    if ($observeNetwork) { $listener.Stop() }
    foreach ($file in @($output, $errorOutput, $netConfig, $tnsConfig)) { if (Test-Path -LiteralPath $file) { Remove-Item -LiteralPath $file -Force } }
    if (Test-Path -LiteralPath $root) { Remove-Item -LiteralPath $root }
}
