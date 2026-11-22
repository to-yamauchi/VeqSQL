# Build a new numbered Windows candidate without installing or overwriting one.
param([Parameter(Mandatory=$true)][ValidateRange(1, 999)][int]$CandidateNumber)
$ErrorActionPreference = 'Stop'
& (Join-Path $PSScriptRoot 'scripts\build-windows.ps1') -CandidateNumber $CandidateNumber
