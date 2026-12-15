# Windows x64 release build. Common UI and Rust sources are not copied or forked.
param(
    [switch]$SkipTests,
    [switch]$FreePreview,
    [ValidateRange(0, 999)][int]$CandidateNumber = 0,
    [ValidateSet('Free', 'Standard', 'LegacyNoMacros')][string]$Edition = 'Standard'
)
$ErrorActionPreference = 'Stop'
if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) {
    throw 'This entry point builds Windows only.'
}
$hostInfo = & rustc -vV
if ($LASTEXITCODE -ne 0 -or -not ($hostInfo -match '^host: x86_64-pc-windows-msvc$')) {
    throw 'Use the Windows x64 MSVC Rust host toolchain.'
}
if ($env:CARGO_BUILD_TARGET -and $env:CARGO_BUILD_TARGET -ne 'x86_64-pc-windows-msvc') {
    throw 'CARGO_BUILD_TARGET must be unset or x86_64-pc-windows-msvc.'
}
$repoRoot = Split-Path -Parent $PSScriptRoot
# UNC/network workspaces can produce unreliable linker artifacts. Keep both the
# core tests and app build on the same local target unless explicitly overridden.
if (-not $env:CARGO_TARGET_DIR) {
    if (-not $env:LOCALAPPDATA) { throw 'LOCALAPPDATA is unavailable; set CARGO_TARGET_DIR to a local directory.' }
    $env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA 'VeqSQL-target'
}
& node (Join-Path $repoRoot 'scripts/manage-locales.cjs') build
if ($LASTEXITCODE -ne 0) { throw 'Translation catalog generation failed' }
$archive = Join-Path $repoRoot '_to_delete\generated-workers'
[IO.Directory]::CreateDirectory($archive) | Out-Null
$buildId = [guid]::NewGuid().ToString('N')
$workerFile = Join-Path $archive ("VeqSqlOdbcWorker-$buildId.exe")
$workerConfig = Join-Path $archive ("tauri-worker-$buildId.json")
$appConfig = Get-Content -Raw -Encoding UTF8 (Join-Path $repoRoot 'src-tauri\tauri.conf.json') | ConvertFrom-Json
$targetRoot = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $repoRoot 'src-tauri\target' }
if ($env:CARGO_BUILD_TARGET) { $targetRoot = Join-Path $targetRoot $env:CARGO_BUILD_TARGET }
$packageName = if ($Edition -eq 'Free') { 'VeqSQL Free' } else { 'VeqSQL' }
$artifact = Join-Path $targetRoot ("release\bundle\nsis\{0}_{1}_x64-setup.exe" -f $packageName, $appConfig.version)
$editionName = if ($Edition -eq 'LegacyNoMacros') { '-legacy-no-macros' } elseif ($Edition -eq 'Free' -and $FreePreview) { '-free-preview' } elseif ($Edition -eq 'Free') { '-free' } else { '-standard' }
$destination = if ($CandidateNumber) { Join-Path $repoRoot ("dist\VeqSQL_{0}_x64{1}-release-candidate-rc{2}-setup.exe" -f $appConfig.version, $editionName, $CandidateNumber) } else { $null }
[string[]]$editionArgs = @(if ($Edition -eq 'LegacyNoMacros') { '--no-default-features' })
if ((Test-Path -LiteralPath $workerFile) -or (Test-Path -LiteralPath $workerConfig)) { throw 'Generated build path already exists; it will not be overwritten' }
if ($destination -and (Test-Path -LiteralPath $destination)) { throw 'Release candidate already exists; choose a new number' }
try {
    & (Join-Path $repoRoot 'src-tauri\worker\build-worker.ps1') -OutputPath $workerFile
    # Each build uses its own archived worker and overlay. No existing output
    # is overwritten or needs to be moved after packaging.
    $overlay = Get-Content -Raw -Encoding UTF8 (Join-Path $repoRoot 'src-tauri\tauri.worker.conf.json') | ConvertFrom-Json
    $overlay.bundle.resources.PSObject.Properties.Remove('worker/VeqSqlOdbcWorker.exe')
    $workerResourcePath = $workerFile.Replace('\','/')
    $overlay.bundle.resources | Add-Member -NotePropertyName $workerResourcePath -NotePropertyValue 'VeqSqlOdbcWorker.exe'
    if ($Edition -eq 'Free') {
        $overlay | Add-Member -NotePropertyName 'productName' -NotePropertyValue 'VeqSQL Free'
        $overlay.bundle | Add-Member -NotePropertyName 'icon' -NotePropertyValue @('icons/icon-free.ico')
        $overlay.bundle | Add-Member -NotePropertyName 'windows' -NotePropertyValue @{ nsis = @{ installerIcon = 'icons/icon-free.ico' } }
    }
    [IO.File]::WriteAllText($workerConfig, ($overlay | ConvertTo-Json -Depth 20), (New-Object Text.UTF8Encoding($false)))
    & node (Join-Path $repoRoot 'scripts/prepare-direct-db.mjs')
    if ($LASTEXITCODE -ne 0) { throw 'Direct database bundle preparation failed' }
    & node (Join-Path $repoRoot 'scripts/check-direct-db-bundle.mjs')
    if ($LASTEXITCODE -ne 0) { throw 'Direct database JAR verification failed' }
    & node (Join-Path $repoRoot 'scripts/prepare-license-catalog.mjs') 'x86_64-pc-windows-msvc' '--offline'
    if ($LASTEXITCODE -ne 0) { throw 'License catalog preparation failed' }
    Push-Location $repoRoot
    try {
        if (-not $SkipTests) {
            & node scripts/test.mjs --preset regression
            if ($LASTEXITCODE -ne 0) { throw 'Regression tests failed' }
        }
        Push-Location (Join-Path $repoRoot 'src-tauri')
        $savedVeqSqlCandidate = $env:VEQSQL_RELEASE_CANDIDATE
        $savedVeqSqlEdition = $env:VEQSQL_EDITION
        try {
            $env:VEQSQL_RELEASE_CANDIDATE = if ($CandidateNumber) { "RC$CandidateNumber" } else { "" }
            $env:VEQSQL_EDITION = $Edition
            # Tauri automatically merges tauri.windows.conf.json on Windows.
            # The worker overlay is Windows-only and used only for packaging.
            & cargo tauri build --features release-safe --config $workerConfig --bundles nsis -- --locked --offline @editionArgs
            if ($LASTEXITCODE -ne 0) { throw 'Windows release candidate build failed' }
        } finally {
            $env:VEQSQL_RELEASE_CANDIDATE = $savedVeqSqlCandidate
            $env:VEQSQL_EDITION = $savedVeqSqlEdition
            Pop-Location
        }
        if (-not (Test-Path -LiteralPath $artifact)) { throw 'Windows installer missing' }
        if ($destination) {
            # File.Copy's no-overwrite form also protects against a concurrent build.
            [IO.File]::Copy($artifact, $destination, $false)
            if ((Get-FileHash -LiteralPath $artifact).Hash -ne (Get-FileHash -LiteralPath $destination).Hash) {
                throw 'Release candidate hash mismatch'
            }
            $artifact = $destination
        }
        Write-Output ('Windows installer: ' + $artifact)
        Write-Output ('SHA-256: ' + (Get-FileHash -LiteralPath $artifact -Algorithm SHA256).Hash)
    } finally { Pop-Location }
} finally { }
