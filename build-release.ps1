# Compatibility entry point for the Windows x64 Japanese installer.
param([switch]$SkipTests)
$ErrorActionPreference = 'Stop'
& (Join-Path $PSScriptRoot 'scripts\build-windows.ps1') -SkipTests:$SkipTests
