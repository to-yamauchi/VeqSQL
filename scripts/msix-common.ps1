function Get-VeqSqlMsixIdentity([string]$IdentityPath) {
    $path = if ($IdentityPath) { $IdentityPath } else { Join-Path (Split-Path -Parent $PSScriptRoot) 'packaging/msix/identity.json' }
    Get-Content -LiteralPath $path -Raw -Encoding UTF8 | ConvertFrom-Json
}

function Assert-VeqSqlMsixPackageIdentity($PackagePath, $Config) {
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = [IO.Compression.ZipFile]::OpenRead((Resolve-Path -LiteralPath $PackagePath).ProviderPath)
    try {
        $entry = $zip.GetEntry('AppxManifest.xml')
        if (-not $entry) { throw 'The package does not contain AppxManifest.xml.' }
        $reader = [IO.StreamReader]::new($entry.Open())
        try { $text = $reader.ReadToEnd() } finally { $reader.Dispose() }
    } finally { $zip.Dispose() }

    [xml]$manifest = $text
    $identity = $manifest.Package.Identity
    $visual = $manifest.GetElementsByTagName('VisualElements', 'http://schemas.microsoft.com/appx/manifest/uap/windows10').Item(0)
    if ($text -match '\bPLACEHOLDER\b' -or $identity.GetAttribute('Name') -cne $Config.name -or
        $identity.GetAttribute('Publisher') -cne $Config.publisher -or
        $manifest.Package.Properties.PublisherDisplayName -cne $Config.publisherDisplayName -or
        $manifest.Package.Properties.DisplayName -cne $Config.displayName -or
        $visual.GetAttribute('DisplayName') -cne $Config.displayName) {
        throw 'The packaged identity or display name differs from packaging/msix/identity.json.'
    }
    $identity.GetAttribute('Version')
}

function Assert-VeqSqlMsixAdministrator {
    $principal = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
    if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
        throw 'Run this script in an elevated Windows PowerShell session on the isolated test PC.'
    }
}
