# Timed native-core soak plus external process memory/handle sampling. No production DBs.
param(
    [ValidateRange(60,7200)][int]$Seconds=600,
    [Parameter(Mandatory=$true)][string]$EvidenceRoot
)
$ErrorActionPreference='Stop'
$repoRoot=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..'))
if(Test-Path -LiteralPath $EvidenceRoot){throw 'Use a new evidence directory'}
New-Item -ItemType Directory -Path $EvidenceRoot | Out-Null
$EvidenceRoot=(Resolve-Path -LiteralPath $EvidenceRoot).Path
$env:VEQSQL_SOAK_SECONDS=[string]$Seconds
$env:VEQSQL_SOAK_PID=Join-Path $EvidenceRoot 'test.pid'
$env:VEQSQL_SOAK_PROGRESS=Join-Path $EvidenceRoot 'progress.json'
$env:VEQSQL_SOAK_SUMMARY=Join-Path $EvidenceRoot 'core-summary.json'
$samples=New-Object 'System.Collections.Generic.List[object]'
$timer=[Diagnostics.Stopwatch]::StartNew()
$lastReport=-30
$testProcessId=$null
$cargo=Start-Process -FilePath 'cargo.exe' -WorkingDirectory $repoRoot -ArgumentList @('test','-p','safesql-core','--all-features','--locked','--offline','--test','stability_soak','--','--ignored','--nocapture','--test-threads=1') -WindowStyle Hidden -PassThru -RedirectStandardOutput (Join-Path $EvidenceRoot 'stdout.log') -RedirectStandardError (Join-Path $EvidenceRoot 'stderr.log')
# Keep the process handle open so Windows PowerShell can read ExitCode after exit.
[void]$cargo.Handle
while(-not $cargo.HasExited){
    if(-not $testProcessId -and (Test-Path -LiteralPath $env:VEQSQL_SOAK_PID)){
        $candidate=Get-Content -Raw -LiteralPath $env:VEQSQL_SOAK_PID
        if($candidate -match '^\d+$'){$testProcessId=[int]$candidate}
    }
    if($testProcessId){
        $p=Get-Process -Id $testProcessId -ErrorAction SilentlyContinue
        if($p){
            $samples.Add([pscustomobject]@{seconds=[math]::Round($timer.Elapsed.TotalSeconds,2);private_bytes=$p.PrivateMemorySize64;working_set_bytes=$p.WorkingSet64;handles=$p.HandleCount;threads=$p.Threads.Count})
        }
    }
    if($timer.Elapsed.TotalSeconds-$lastReport -ge 30){
        $lastReport=$timer.Elapsed.TotalSeconds
        if(Test-Path -LiteralPath $env:VEQSQL_SOAK_PROGRESS){
            try{$progress=Get-Content -Raw -LiteralPath $env:VEQSQL_SOAK_PROGRESS | ConvertFrom-Json;Write-Output ('soak: '+$progress.cycles+' cycles, '+$progress.cancellations+' stops, '+[math]::Round($progress.elapsed_seconds)+' seconds')}catch{}
        }else{Write-Output 'soak: compiling / starting'}
    }
    Start-Sleep -Seconds 1
    $cargo.Refresh()
}
$cargo.WaitForExit()
$samples | ConvertTo-Json -Depth 3 | Set-Content -LiteralPath (Join-Path $EvidenceRoot 'core-memory-samples.json') -Encoding UTF8
if($samples.Count){
    $report=[pscustomobject]@{samples=$samples.Count;first=$samples[0];last=$samples[$samples.Count-1];peak_private_bytes=($samples | Measure-Object private_bytes -Maximum).Maximum;peak_working_set_bytes=($samples | Measure-Object working_set_bytes -Maximum).Maximum;peak_handles=($samples | Measure-Object handles -Maximum).Maximum;peak_threads=($samples | Measure-Object threads -Maximum).Maximum}
    $report | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $EvidenceRoot 'core-memory-summary.json') -Encoding UTF8
}
$exitCode=$cargo.ExitCode
if($null -eq $exitCode){throw ('Cargo exit code unavailable; inspect evidence: '+$EvidenceRoot)}
if($exitCode -ne 0){throw ('Soak failed; see logs: '+$EvidenceRoot)}
if(-not (Test-Path -LiteralPath $env:VEQSQL_SOAK_SUMMARY)){throw 'Soak summary missing'}
Write-Output ('Soak passed; evidence: '+$EvidenceRoot)
