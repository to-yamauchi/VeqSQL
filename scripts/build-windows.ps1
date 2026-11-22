# Windows x64 release build. Common UI and Rust sources are not copied or forked.
param(
    [switch]$SkipTests,
    [ValidateRange(0, 999)][int]$CandidateNumber = 0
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
$workerFile = Join-Path $repoRoot 'src-tauri\worker\VeqSqlOdbcWorker.exe'
$appConfig = Get-Content -Raw -Encoding UTF8 (Join-Path $repoRoot 'src-tauri\tauri.conf.json') | ConvertFrom-Json
$targetRoot = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $repoRoot 'src-tauri\target' }
if ($env:CARGO_BUILD_TARGET) { $targetRoot = Join-Path $targetRoot $env:CARGO_BUILD_TARGET }
$artifact = Join-Path $targetRoot ("release\bundle\nsis\VeqSQL_{0}_x64-setup.exe" -f $appConfig.version)
$destination = if ($CandidateNumber) { Join-Path $repoRoot ("dist\VeqSQL_{0}_x64-release-candidate-rc{1}-setup.exe" -f $appConfig.version, $CandidateNumber) } else { $null }
if (Test-Path -LiteralPath $workerFile) { throw 'Worker output already exists; it will not be overwritten' }
if ($destination -and (Test-Path -LiteralPath $destination)) { throw 'Release candidate already exists; choose a new number' }
$created = $false
try {
    & (Join-Path $repoRoot 'src-tauri\worker\build-worker.ps1') -OutputPath $workerFile
    $created = $true
    Push-Location $repoRoot
    try {
        if (-not $SkipTests) {
            & cargo test -p safesql-core --all-features --locked --offline --lib
            if ($LASTEXITCODE -ne 0) { throw 'Core tests failed' }
            & node --test ui/tests/*.test.cjs
            if ($LASTEXITCODE -ne 0) { throw 'UI tests failed' }
            & cargo test --manifest-path src-tauri/Cargo.toml --features release-safe --locked --offline
            if ($LASTEXITCODE -ne 0) { throw 'App tests failed' }
        }
        Push-Location (Join-Path $repoRoot 'src-tauri')
        try {
            # Tauri automatically merges tauri.windows.conf.json on Windows.
            # The worker overlay is Windows-only and used only for packaging.
            & cargo tauri build --features release-safe --config tauri.worker.conf.json --bundles nsis -- --locked --offline
            if ($LASTEXITCODE -ne 0) { throw 'Windows release candidate build failed' }
        } finally { Pop-Location }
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
} finally {
    if ($created -and (Test-Path -LiteralPath $workerFile)) { Remove-Item -LiteralPath $workerFile }
}
