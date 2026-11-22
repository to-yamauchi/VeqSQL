param([Parameter(Mandatory=$true)][int]$ProcessId,[Parameter(Mandatory=$true)][string]$OutputPath)
$ErrorActionPreference='Stop'
$entries=Get-CimInstance Win32_Process
$ids=New-Object 'System.Collections.Generic.HashSet[int]'
[void]$ids.Add($ProcessId)
do {
    $changed=$false
    foreach($entry in $entries){
        if($ids.Contains([int]$entry.ParentProcessId) -and $ids.Add([int]$entry.ProcessId)){$changed=$true}
    }
} while($changed)
$rows=@(foreach($entry in $entries){
    if($ids.Contains([int]$entry.ProcessId)){
        $p=Get-Process -Id $entry.ProcessId -ErrorAction SilentlyContinue
        if($p){
            $role=if($entry.ProcessId -eq $ProcessId){'app'}elseif($entry.CommandLine -match '--type=([^ ]+)'){$matches[1]}else{'browser'}
            [pscustomobject]@{pid=$p.Id;role=$role;private_bytes=$p.PrivateMemorySize64;working_set_bytes=$p.WorkingSet64}
        }
    }
})
# Never persist the command line, which can contain profile paths or credentials.
$rows | ConvertTo-Json | Set-Content -LiteralPath $OutputPath -Encoding UTF8
$rows | Select-Object pid,role,@{n='PrivateMiB';e={[math]::Round($_.private_bytes/1MB,1)}}
