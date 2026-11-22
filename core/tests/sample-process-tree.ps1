# Sample only an explicitly selected app process and its descendants.
param(
    [Parameter(Mandatory=$true)][int]$ProcessId,
    [Parameter(Mandatory=$true)][string]$EvidenceRoot,
    [ValidateRange(30,7200)][int]$Seconds=900
)
$ErrorActionPreference='Stop'
$initial=Get-Process -Id $ProcessId
$started=$initial.StartTime
if(Test-Path -LiteralPath $EvidenceRoot){throw 'Use a new evidence directory'}
New-Item -ItemType Directory -Path $EvidenceRoot | Out-Null
$samples=New-Object 'System.Collections.Generic.List[object]'
$timer=[Diagnostics.Stopwatch]::StartNew()
while($timer.Elapsed.TotalSeconds -lt $Seconds){
    $root=Get-Process -Id $ProcessId -ErrorAction SilentlyContinue
    if(-not $root -or $root.StartTime -ne $started){break}
    $all=Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId,Name
    $ids=New-Object 'System.Collections.Generic.HashSet[int]'
    [void]$ids.Add($ProcessId)
    do{
        $changed=$false
        foreach($entry in $all){
            if($ids.Contains([int]$entry.ParentProcessId) -and $ids.Add([int]$entry.ProcessId)){$changed=$true}
        }
    }while($changed)
    $processes=@(foreach($id in $ids){Get-Process -Id $id -ErrorAction SilentlyContinue})
    $row=[pscustomobject]@{
        seconds=[math]::Round($timer.Elapsed.TotalSeconds,2)
        process_count=$processes.Count
        private_bytes=($processes | Measure-Object PrivateMemorySize64 -Sum).Sum
        working_set_bytes=($processes | Measure-Object WorkingSet64 -Sum).Sum
        handles=($processes | Measure-Object HandleCount -Sum).Sum
        threads=($processes | ForEach-Object {$_.Threads.Count} | Measure-Object -Sum).Sum
        root_responding=$root.Responding
    }
    $samples.Add($row)
    $row | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $EvidenceRoot 'latest.json') -Encoding UTF8
    if($samples.Count%15 -eq 0){Write-Output ('UI sample '+$samples.Count+': private MiB='+[math]::Round($row.private_bytes/1MB,1)+', handles='+$row.handles+', responding='+$row.root_responding)}
    Start-Sleep -Seconds 2
}
$samples | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $EvidenceRoot 'samples.json') -Encoding UTF8
if($samples.Count){
    [pscustomobject]@{root_pid=$ProcessId;samples=$samples.Count;elapsed_seconds=$timer.Elapsed.TotalSeconds;first=$samples[0];last=$samples[$samples.Count-1];peak_private_bytes=($samples | Measure-Object private_bytes -Maximum).Maximum;peak_handles=($samples | Measure-Object handles -Maximum).Maximum;not_responding_samples=@($samples | Where-Object {-not $_.root_responding}).Count} |
        ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $EvidenceRoot 'summary.json') -Encoding UTF8
}
Write-Output ('Process tree sampling finished: '+$EvidenceRoot)
