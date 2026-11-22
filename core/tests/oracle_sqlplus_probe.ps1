# 専用のlocalhost待受へSQL*Plusでダミー接続し、Oracleクライアントの通信開始を観測する。
$ErrorActionPreference = 'Stop'
$client = 'D:\SafeSQL-oracle-sqlplus-probe-20261120\instantclient_23_26'
$listener = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, 0)
$listener.Start()
$port = $listener.LocalEndpoint.Port
$process = $null
try {
    $start = [System.Diagnostics.ProcessStartInfo]::new()
    $start.FileName = Join-Path $client 'sqlplus.exe'
    $start.Arguments = '-L /nolog'
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.EnvironmentVariables['PATH'] = "$client;$env:PATH"
    $process = [System.Diagnostics.Process]::Start($start)
    $dummy = [guid]::NewGuid().ToString('N')
    $process.StandardInput.WriteLine("connect safesql_probe/$dummy@//127.0.0.1:$port/FREEPDB1")
    $process.StandardInput.WriteLine('exit')
    $process.StandardInput.Close()
    $reached = $false
    $clock = [System.Diagnostics.Stopwatch]::StartNew()
    do {
        if ($listener.Pending()) { $reached = $true }
        $exited = $process.WaitForExit(250)
    } while (-not $exited -and $clock.ElapsedMilliseconds -lt 20000)
    if (-not $exited) { $process.Kill(); $process.WaitForExit(); Write-Output 'worker_timeout_after_20s' }
    Write-Output ('local_tcp_attempt=' + $reached)
    $output = $process.StandardOutput.ReadToEnd() + $process.StandardError.ReadToEnd()
    if ($output -match 'ORA-[0-9]{5}') { Write-Output ('oracle_code=' + $matches[0]) }
} finally {
    $listener.Stop()
    if ($null -ne $process) { $process.Dispose() }
}
