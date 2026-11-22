# Only this named, labeled temporary database is started and removed.
param([switch]$Worker, [switch]$ReleaseWorker, [switch]$UnicodeLobProbe, [switch]$BinaryLobProbe, [switch]$ManagedBinaryLobProbe, [ValidateRange(1,1800)][int]$ReadyTimeoutSeconds = 600)
$ErrorActionPreference = 'Stop'
$container = 'safesql-oracle-recovery-20261120'
$image = 'container-registry.oracle.com/database/free:latest-lite'
$testId = $null
$workerExe = $null
try {
    if ($ReleaseWorker) {
        $workerExe = Join-Path $env:TEMP ('safesql-oracle-release-worker-' + [guid]::NewGuid().ToString('N') + '.exe')
        & (Join-Path $PSScriptRoot '..\..\src-tauri\worker\build-worker.ps1') -OutputPath $workerExe
    }
    if ((& docker ps -a --filter "name=^/${container}$" --format '{{.Names}}') -contains $container) { throw 'Dedicated Oracle container name is already in use' }
    $env:ORACLE_PWD = 'Sa1' + [guid]::NewGuid().ToString('N').Substring(0,20)
    $testId = (& docker run -d --name $container --label safesql.test=oracle-long-text -e ORACLE_PWD -p 127.0.0.1:11521:1521 $image).Trim()
    if ($LASTEXITCODE -ne 0 -or $testId -notmatch '^[a-f0-9]{64}$') { throw 'Could not start dedicated Oracle container' }
    $ready = $false
    $wait = [System.Diagnostics.Stopwatch]::StartNew()
    while ($wait.Elapsed.TotalSeconds -lt $ReadyTimeoutSeconds) {
        $state = & docker inspect --format '{{.State.Status}} {{if .State.Health}}{{.State.Health.Status}}{{end}}' $testId
        if ($LASTEXITCODE -ne 0 -or $state -match '^exited') { throw 'Dedicated Oracle container exited' }
        if ($state -eq 'running healthy') { $ready = $true; break }
        Start-Sleep -Seconds 1
    }
    if (-not $ready) { throw 'Dedicated Oracle container did not become ready' }
    if ($ManagedBinaryLobProbe) { & (Join-Path $PSScriptRoot 'oracle_worker_probe.ps1') -ManagedBinaryLobProbe }
    elseif ($BinaryLobProbe) { & (Join-Path $PSScriptRoot 'oracle_worker_probe.ps1') -BinaryLobProbe }
    elseif ($UnicodeLobProbe) { & (Join-Path $PSScriptRoot 'oracle_worker_probe.ps1') -UnicodeLobProbe }
    elseif ($ReleaseWorker) { & (Join-Path $PSScriptRoot 'oracle_worker_probe.ps1') -WorkerExe $workerExe }
    elseif ($Worker) { & (Join-Path $PSScriptRoot 'oracle_worker_probe.ps1') }
    else { & (Join-Path $PSScriptRoot 'oracle_worker_probe.ps1') -Standard }
    if (-not $?) { throw 'Oracle regression tests failed' }
} finally {
    Remove-Item Env:ORACLE_PWD -ErrorAction SilentlyContinue
    if ($testId -match '^[a-f0-9]{64}$') {
        $inspection = & docker inspect $testId | ConvertFrom-Json
        if ($LASTEXITCODE -eq 0 -and $inspection[0].Id -eq $testId -and $inspection[0].Config.Labels.'safesql.test' -eq 'oracle-long-text' -and $inspection[0].Config.Image -eq $image) {
            & docker stop $testId | Out-Null
            & docker rm $testId | Out-Null
        } else { Write-Error 'Could not verify dedicated Oracle container for cleanup' }
    }
    if ($workerExe -and (Test-Path -LiteralPath $workerExe)) { Remove-Item -LiteralPath $workerExe }
}
