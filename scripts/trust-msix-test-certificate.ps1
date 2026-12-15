[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$PackagePath,
    [Parameter(Mandatory)][string]$CertificatePath,
    [Parameter(Mandatory)][string]$RecordPath
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'msix-common.ps1')
Assert-VeqSqlMsixAdministrator
$config = Get-VeqSqlMsixIdentity
$package = (Resolve-Path -LiteralPath $PackagePath).ProviderPath
$certificate = (Resolve-Path -LiteralPath $CertificatePath).ProviderPath
$version = Assert-VeqSqlMsixPackageIdentity $package $config
if ($package -notlike '*-test-signed.msix' -or [IO.Path]::GetExtension($certificate) -ine '.cer') {
    throw 'Use the test-signed MSIX and its public .cer file.'
}
if ([Security.Cryptography.X509Certificates.X509Certificate2]::GetCertContentType($certificate) -ne 'Cert') {
    throw 'The certificate file must contain a single public certificate.'
}

$signingPath = Join-Path (Split-Path -Parent $certificate) 'VeqSQL-MSIX-Trial-signing.json'
$signing = Get-Content -LiteralPath $signingPath -Raw -Encoding UTF8 | ConvertFrom-Json
$hash = (Get-FileHash -LiteralPath $package -Algorithm SHA256).Hash
$sig = Get-AuthenticodeSignature -LiteralPath $package
$public = [Security.Cryptography.X509Certificates.X509Certificate2]::new($certificate)
try {
    $usage = $public.Extensions | Where-Object { $_.Oid.Value -eq '2.5.29.37' }
    if ($public.HasPrivateKey -or $public.Subject -cne $config.publisher -or $public.Issuer -cne $public.Subject -or
        $public.NotBefore -gt (Get-Date) -or $public.NotAfter -le (Get-Date) -or
        ($public.NotAfter - $public.NotBefore).TotalDays -gt 15 -or
        '1.3.6.1.5.5.7.3.3' -notin $usage.EnhancedKeyUsages.Value -or
        $sig.Status -notin @('Valid', 'UnknownError', 'NotTrusted') -or $sig.SignerCertificate.Thumbprint -ne $public.Thumbprint -or
        $signing.package -ne $hash -or $signing.thumbprint -ne $public.Thumbprint) {
        throw 'The package signer, build record and public test certificate must match.'
    }

    $store = "Cert:\LocalMachine\TrustedPeople\$($public.Thumbprint)"
    $present = Test-Path -LiteralPath $store
    $audit = [ordered]@{
        machine = [Environment]::MachineName; publisher = $config.publisher; packageName = $config.name
        version = $version; packageSha256 = $hash; thumbprint = $public.Thumbprint
        previouslyTrusted = $present; state = 'pending'; inspectedAt = [DateTimeOffset]::Now.ToString('o')
    }
    $record = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($RecordPath)
    $stream = [IO.File]::Open($record, [IO.FileMode]::CreateNew)
    try {
        $bytes = [Text.Encoding]::UTF8.GetBytes(($audit | ConvertTo-Json))
        $stream.Write($bytes, 0, $bytes.Length)
    } finally { $stream.Dispose() }
    try {
        if (-not $present) {
            $trustedPeople = [Security.Cryptography.X509Certificates.X509Store]::new('TrustedPeople', 'LocalMachine')
            try { $trustedPeople.Open('ReadWrite'); $trustedPeople.Add($public) }
            finally { $trustedPeople.Dispose() }
        }
        if (-not (Test-Path -LiteralPath $store) -or (Get-AuthenticodeSignature -LiteralPath $package).Status -ne 'Valid') {
            throw "Trust verification failed. Keep the cleanup record: $record"
        }
    } catch {
        if (-not $present) {
            try { & (Join-Path $PSScriptRoot 'remove-msix-test-certificate.ps1') -RecordPath $record | Out-Null }
            catch { Write-Warning "Automatic removal could not be verified. Keep the cleanup record: $record" }
        }
        throw
    }
    $audit.state = 'trusted'
    $audit | ConvertTo-Json | Set-Content -LiteralPath $record -Encoding UTF8
    $audit | ConvertTo-Json
} finally { $public.Dispose() }
