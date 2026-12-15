# Build a Windows x64 MSIX from an existing, complete Windows application build.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$AppDirectory,
    [Parameter(Mandatory)][string]$OutputDirectory,
    [string]$Version,
    [string]$IdentityPath,
    [ValidateSet('Standard', 'Free')][string]$Edition = 'Standard',
    [switch]$TestSign,
    [ValidatePattern('^[A-Fa-f0-9]{40}$')][string]$TestThumbprint
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'msix-common.ps1')
$repo = Split-Path -Parent $PSScriptRoot
$project = Join-Path $repo 'packaging/msix'
$config = Get-VeqSqlMsixIdentity $IdentityPath
if ($Edition -eq 'Free') {
    if (-not $IdentityPath) { throw 'Free requires its own Partner Center identity file.' }
    $standardIdentity = Get-VeqSqlMsixIdentity
    if ($config.name -ceq $standardIdentity.name -or $config.displayName -cne 'VeqSQL Free') {
        throw 'Free must use its own product identity and display name.'
    }
}
if (-not $Version) { $Version = $config.version }
if ($Version -notmatch '^\d{1,5}(\.\d{1,5}){3}$' -or @($Version.Split('.') | Where-Object { [int]$_ -gt 65535 }).Count -gt 0) {
    throw 'Version must have four components, each from 0 through 65535.'
}
if (-not $TestSign -and ([int]($Version.Split('.')[0]) -eq 0 -or [int]($Version.Split('.')[3]) -ne 0)) {
    throw 'Store submissions must use a non-zero major version and a zero fourth component.'
}
if ($TestThumbprint -and -not $TestSign) { throw 'Specify -TestSign when using -TestThumbprint.' }
$trialName = 'VeqSQL MSIX local trial only'
if ($TestThumbprint) {
    $cert = Get-Item -LiteralPath "Cert:\CurrentUser\My\$TestThumbprint"
    if ($cert.Subject -cne $config.publisher -or $cert.Issuer -cne $cert.Subject -or
        $cert.FriendlyName -cne $trialName -or -not $cert.HasPrivateKey -or
        $cert.NotAfter -le (Get-Date)) {
        throw 'Use an unexpired local trial certificate previously created by this script.'
    }
}

$kitRoot = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits/10/bin'
if (-not (Test-Path -LiteralPath $kitRoot)) { throw 'Install the Windows SDK with MakeAppx, MakePri and SignTool.' }
$sdk = Get-ChildItem -LiteralPath $kitRoot -Directory | Where-Object { $_.Name -match '^\d+(\.\d+){3}$' } |
    Sort-Object { [version]$_.Name } -Descending | Where-Object {
        (Test-Path -LiteralPath (Join-Path $_.FullName 'x64/MakeAppx.exe')) -and
        (Test-Path -LiteralPath (Join-Path $_.FullName 'x64/MakePri.exe')) -and
        (-not $TestSign -or (Test-Path -LiteralPath (Join-Path $_.FullName 'x64/SignTool.exe')))
    } | Select-Object -First 1
if (-not $sdk) { throw 'Install the Windows SDK with MakeAppx, MakePri and SignTool.' }

$payload = @('VeqSQL.exe', 'VeqSQL-Cmd.cmd', 'VeqSqlOdbcWorker.exe', 'direct-db', 'licenses')
$source = (Resolve-Path -LiteralPath $AppDirectory).Path
foreach ($entry in $payload) {
    if (-not (Test-Path -LiteralPath (Join-Path $source $entry))) { throw "Missing application payload: $entry" }
}
$output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
if (Test-Path -LiteralPath $output) { throw 'Choose a new output directory.' }
$stage = Join-Path $output 'package'
$assets = Join-Path $stage 'Assets'
[void][IO.Directory]::CreateDirectory($assets)
foreach ($entry in $payload) { Copy-Item -LiteralPath (Join-Path $source $entry) -Destination $stage -Recurse }

$manifest = New-Object System.Xml.XmlDocument
$manifest.Load((Join-Path $project 'AppxManifest.xml'))
$manifest.Package.Identity.SetAttribute('Name', $config.name)
$manifest.Package.Identity.SetAttribute('Publisher', $config.publisher)
$manifest.Package.Identity.SetAttribute('Version', $Version)
$manifest.Package.Properties.DisplayName = $config.displayName
$manifest.Package.Properties.PublisherDisplayName = $config.publisherDisplayName
$visual = $manifest.GetElementsByTagName('VisualElements', 'http://schemas.microsoft.com/appx/manifest/uap/windows10').Item(0)
$visual.SetAttribute('DisplayName', $config.displayName)
$manifest.Package.Dependencies.TargetDeviceFamily.SetAttribute('MinVersion', $config.minVersion)
$manifest.Package.Dependencies.TargetDeviceFamily.SetAttribute('MaxVersionTested', $config.maxVersionTested)
$manifest.Save((Join-Path $stage 'AppxManifest.xml'))

Add-Type -AssemblyName System.Drawing
function Write-MsixLogo([Drawing.Image]$Image, [string]$Path, [int]$Width, [int]$Height, [int]$Size,
    [Drawing.Color]$Background = [Drawing.Color]::Transparent) {
    $bitmap = [Drawing.Bitmap]::new($Width, $Height)
    try {
        $graphics = [Drawing.Graphics]::FromImage($bitmap)
        try {
            $graphics.Clear($Background)
            $graphics.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
            $graphics.DrawImage($Image, [int](($Width-$Size)/2), [int](($Height-$Size)/2), $Size, $Size)
        } finally { $graphics.Dispose() }
        $bitmap.Save($Path, [Drawing.Imaging.ImageFormat]::Png)
    } finally { $bitmap.Dispose() }
}

$iconPath = if ($Edition -eq 'Free') { Join-Path $repo 'veqsql-logo-free/icon-free-1024.png' } else { Join-Path $repo 'src-tauri/icons/icon.png' }
$icon = [Drawing.Image]::FromFile($iconPath)
try {
    foreach ($asset in @(@('Square44x44Logo',44,44), @('Square150x150Logo',150,150), @('Wide310x150Logo',310,150))) {
        $width = $asset[1]
        $height = $asset[2]
        $size = [int]([Math]::Min($width, $height) * 0.8)
        Write-MsixLogo $icon (Join-Path $assets ($asset[0] + '.png')) $width $height $size
    }
    foreach ($size in @(16,20,24,30,32,36,40,44,48,60,64,72,80,96,256)) {
        $stem = "Square44x44Logo.targetsize-$size"
        Write-MsixLogo $icon (Join-Path $assets "${stem}_altform-unplated.png") $size $size $size
        Copy-Item -LiteralPath (Join-Path $assets "${stem}_altform-unplated.png") -Destination (Join-Path $assets "${stem}_altform-lightunplated.png")
    }
} finally { $icon.Dispose() }

$storeIconPath = if ($Edition -eq 'Free') { Join-Path $repo 'veqsql-logo-free/icon-free-1024.png' } else { Join-Path $project 'StoreIcon300.png' }
$storeIcon = [Drawing.Image]::FromFile($storeIconPath)
try {
    if ($Edition -eq 'Standard' -and ($storeIcon.Width -ne 300 -or $storeIcon.Height -ne 300)) {
        throw 'The Store listing icon must be 300 by 300 pixels.'
    }
    Write-MsixLogo $storeIcon (Join-Path $assets 'StoreLogo.png') 50 50 50 ([Drawing.Color]::White)
} finally { $storeIcon.Dispose() }

$makePri = Join-Path $sdk.FullName 'x64/MakePri.exe'
$priConfig = Join-Path $output 'priconfig.xml'
& $makePri createconfig /cf $priConfig /dq en-US
if ($LASTEXITCODE -ne 0) { throw 'MakePri could not create its configuration.' }
& $makePri new /pr $stage /cf $priConfig /of (Join-Path $stage 'resources.pri')
if ($LASTEXITCODE -ne 0) { throw 'MakePri could not index the Windows icon variants.' }

$variant = if ($TestSign) { 'test-signed' } else { 'store-unsigned' }
$msix = Join-Path $output "VeqSQL-$Version-x64-$variant.msix"
& (Join-Path $sdk.FullName 'x64/MakeAppx.exe') pack /d $stage /p $msix /h SHA256
if ($LASTEXITCODE -ne 0) { throw 'MakeAppx failed.' }
if ((Assert-VeqSqlMsixPackageIdentity $msix $config) -cne $Version) { throw 'The packed version does not match the requested version.' }

if ($TestSign) {
    if (-not $TestThumbprint) {
        $cert = New-SelfSignedCertificate -Type CodeSigningCert -Subject $config.publisher `
            -FriendlyName $trialName -CertStoreLocation Cert:\CurrentUser\My `
            -KeyExportPolicy NonExportable -NotAfter (Get-Date).AddDays(14)
    }
    if ($cert.Subject -cne $config.publisher -or -not $cert.HasPrivateKey) { throw 'Trial certificate must match the manifest publisher and have a private key.' }
    & (Join-Path $sdk.FullName 'x64/SignTool.exe') sign /fd SHA256 /sha1 $cert.Thumbprint $msix
    if ($LASTEXITCODE -ne 0) { throw 'SignTool failed.' }
    $signed = Get-AuthenticodeSignature -LiteralPath $msix
    if ($signed.SignerCertificate.Subject -cne $config.publisher -or $signed.SignerCertificate.Thumbprint -ne $cert.Thumbprint) {
        throw 'The packaged signer differs from the configured test certificate.'
    }
    [void](Export-Certificate -Cert $cert -FilePath (Join-Path $output 'VeqSQL-MSIX-Trial.cer'))
    $hash = Get-FileHash -LiteralPath $msix -Algorithm SHA256
    [ordered]@{ package = $hash.Hash; thumbprint = $cert.Thumbprint } | ConvertTo-Json |
        Set-Content -LiteralPath (Join-Path $output 'VeqSQL-MSIX-Trial-signing.json') -Encoding UTF8
    Write-Output "Trial signing certificate: $($cert.Thumbprint)"
} else {
    if ($Edition -eq 'Free') {
        $listingIcon = [Drawing.Image]::FromFile($storeIconPath)
        try { Write-MsixLogo $listingIcon (Join-Path $output 'StoreIcon300.png') 300 300 300 } finally { $listingIcon.Dispose() }
    } else { Copy-Item -LiteralPath $storeIconPath -Destination (Join-Path $output 'StoreIcon300.png') }
}
Get-FileHash -LiteralPath $msix -Algorithm SHA256
