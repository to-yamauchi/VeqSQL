# Build the Windows x64 Access/Oracle worker. Test hooks require -TestHooks.
param([Parameter(Mandatory=$true)][string]$OutputPath,[switch]$TestHooks)
$ErrorActionPreference = 'Stop'
$compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
if (-not (Test-Path -LiteralPath $compiler)) { throw '64-bit .NET Framework C# compiler was not found' }
$destination = [System.IO.Path]::GetFullPath($OutputPath)
$directory = [System.IO.Path]::GetDirectoryName($destination)
if (-not (Test-Path -LiteralPath $directory -PathType Container)) { throw 'Worker output directory does not exist' }
$source = Join-Path $PSScriptRoot 'SafeSqlOdbcWorker.cs'
$providerDirectory=Join-Path $PSScriptRoot 'oracle-provider'
$providerManifest=Get-Content -Encoding UTF8 -LiteralPath (Join-Path $providerDirectory 'manifest.json') -Raw | ConvertFrom-Json
$arguments=@('/nologo','/target:exe','/platform:x64','/optimize+','/r:System.Data.dll','/r:System.Web.Extensions.dll',"/out:$destination")
$arguments+=if($TestHooks){'/define:SAFESQL_ORACLE_MANAGED,SAFESQL_WORKER_TEST'}else{'/define:SAFESQL_ORACLE_MANAGED'}
foreach($entry in $providerManifest){
    if([IO.Path]::GetFileName($entry.file) -ne $entry.file){throw 'Invalid provider manifest'}
    $dll=Join-Path $providerDirectory $entry.file
    if((Get-FileHash -LiteralPath $dll -Algorithm SHA256).Hash -ne $entry.sha256){throw 'Oracle provider integrity check failed'}
    $arguments+="/resource:$dll,VeqSQL.Oracle.$($entry.file)"
}
$arguments+="/r:$(Join-Path $providerDirectory 'Oracle.ManagedDataAccess.dll')"
$arguments+=$source
$arguments+=(Join-Path $PSScriptRoot 'OracleProvider.cs')
& $compiler @arguments
if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $destination -PathType Leaf)) { throw 'ODBC worker build failed' }
