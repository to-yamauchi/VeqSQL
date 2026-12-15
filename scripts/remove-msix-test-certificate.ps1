[CmdletBinding()]
param([Parameter(Mandatory)][string]$RecordPath)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'msix-common.ps1')
Assert-VeqSqlMsixAdministrator
$config = Get-VeqSqlMsixIdentity
$record = (Resolve-Path -LiteralPath $RecordPath).ProviderPath
$audit = Get-Content -LiteralPath $record -Raw -Encoding UTF8 | ConvertFrom-Json
if ($audit.machine -ine [Environment]::MachineName -or $audit.publisher -cne $config.publisher -or
    $audit.packageName -cne $config.name -or $audit.thumbprint -notmatch '^[A-Fa-f0-9]{40}$' -or
    $audit.previouslyTrusted -isnot [bool] -or $audit.state -notin @('pending','trusted','removed')) {
    throw 'Use the record created on this test PC by trust-msix-test-certificate.ps1.'
}
if ($audit.previouslyTrusted) {
    Write-Output 'The certificate predated this test. Its trust is preserved.'
    return
}

$path = "Cert:\LocalMachine\TrustedPeople\$($audit.thumbprint)"
if (Test-Path -LiteralPath $path) {
    $certificate = Get-Item -LiteralPath $path
    if ($certificate.Thumbprint -ne $audit.thumbprint -or $certificate.Subject -cne $audit.publisher -or $certificate.Issuer -cne $certificate.Subject) {
        throw 'The stored certificate does not match this test record.'
    }
    Remove-Item -LiteralPath $path
}
if (Test-Path -LiteralPath $path) { throw 'The test certificate is still trusted.' }
$audit.state = 'removed'
$audit | Add-Member -NotePropertyName removedAt -NotePropertyValue ([DateTimeOffset]::Now.ToString('o')) -Force
$audit | ConvertTo-Json | Set-Content -LiteralPath $record -Encoding UTF8
$audit | ConvertTo-Json
