# VeqSQL ビルドスクリプト（Windows）
# 足りない前提（Rust / VS Build Tools / WebView2 / tauri-cli）を winget で自動インストールし、ビルドまで行う。
# 使い方: build.cmd をダブルクリック（推奨）。または PowerShell で  .\build.ps1
#   -SkipTests  テストを省略 / -Dev  インストーラを作らず開発起動 / -NoInstall  自動インストールをしない
param([switch]$SkipTests, [switch]$Dev, [switch]$NoInstall)
$ErrorActionPreference = "Continue"
Set-Location $PSScriptRoot
# ネットワークドライブ(Y:)上ではビルドが失敗するため、成果物の作業フォルダはローカルに置く
$env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA "VeqSQL-target"
try { [Console]::OutputEncoding = [System.Text.Encoding]::UTF8 } catch {}

function Step($m) { Write-Host ""; Write-Host "== $m ==" -ForegroundColor Cyan }
function Fail($m) { Write-Host ""; Write-Host "[失敗] $m" -ForegroundColor Red; exit 1 }
function Has($name) { return [bool](Get-Command $name -ErrorAction SilentlyContinue) }
function RefreshPath {
  $m = [Environment]::GetEnvironmentVariable("Path", "Machine"); $u = [Environment]::GetEnvironmentVariable("Path", "User")
  $env:Path = "$m;$u;$env:USERPROFILE\.cargo\bin"
}
function Run([string]$exe, [string[]]$a) {
  & $exe @a
  if ($LASTEXITCODE -ne 0) { Fail "$exe $($a -join ' ') が失敗しました（終了コード $LASTEXITCODE）。上のエラー内容を確認してください。" }
}
function WingetInstall([string]$id, [string[]]$extra) {
  if ($NoInstall) { Fail "$id が必要です（-NoInstall 指定のため自動インストールしません）。" }
  if (-not (Has winget)) { Fail "winget が見つかりません。Microsoft Store の『アプリ インストーラー』を更新するか、$id を手動でインストールしてください。" }
  Write-Host "インストール: $id" -ForegroundColor Yellow
  $w = @("install", "-e", "--id", $id, "--accept-package-agreements", "--accept-source-agreements")
  if ($extra) { $w += $extra }
  & winget @w
  # -1978335189 = すでに最新（インストール不要）
  if ($LASTEXITCODE -ne 0 -and $LASTEXITCODE -ne -1978335189) { Fail "$id のインストールに失敗しました（終了コード $LASTEXITCODE）。" }
  RefreshPath
}
function HasMsvc {
  $vw = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
  if (-not (Test-Path $vw)) { return $false }
  $p = & $vw -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -latest -property installationPath
  return [bool]$p
}
function HasWebView2 {
  $k = "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
  return (Test-Path "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\$k") -or (Test-Path "HKLM:\SOFTWARE\Microsoft\EdgeUpdate\Clients\$k") -or (Test-Path "HKCU:\SOFTWARE\Microsoft\EdgeUpdate\Clients\$k")
}

RefreshPath

Step "1/5 Rust"
if (-not (Has cargo)) {
  WingetInstall "Rustlang.Rustup"
  if (-not (Has cargo)) { Fail "Rust を入れましたが cargo が見つかりません。PowerShell（またはこのウィンドウ）を閉じて、もう一度 build.cmd を実行してください。" }
}
$host_ = (& rustc -vV) -join "`n"
if ($host_ -notmatch "host: x86_64-pc-windows-msvc") { Write-Host "MSVC ツールチェーンに切り替えます"; Run rustup @("default", "stable-x86_64-pc-windows-msvc") }
Write-Host (& rustc --version)

Step "2/5 Visual Studio Build Tools（C++）"
if (-not (HasMsvc)) {
  Write-Host "C++ ビルドツールが見つかりません。インストールします（数GB・10〜20分。管理者の確認画面が出たら『はい』）。" -ForegroundColor Yellow
  WingetInstall "Microsoft.VisualStudio.2022.BuildTools" @("--override", "--wait --passive --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended")
  if (-not (HasMsvc)) { Fail "C++ ビルドツールを確認できません。再起動してからもう一度 build.cmd を実行してください。" }
} else { Write-Host "OK" }

Step "3/5 WebView2 ランタイム"
if (-not (HasWebView2)) { WingetInstall "Microsoft.EdgeWebView2Runtime" } else { Write-Host "OK" }

Step "4/5 tauri-cli"
& cargo tauri --version *> $null
if ($LASTEXITCODE -ne 0) {
  Write-Host "tauri-cli をインストールします（初回のみ・5〜15分）" -ForegroundColor Yellow
  Run cargo @("install", "tauri-cli", "--version", "^2", "--locked")
} else { Write-Host (& cargo tauri --version) }

if (-not $SkipTests) {
  Step "コアのテスト"
  Run cargo @("test", "-p", "safesql-core")
}

Push-Location (Join-Path $PSScriptRoot "src-tauri")
try {
  if ($Dev) { Step "開発起動"; Run cargo @("tauri", "dev"); return }
  Step "5/5 ビルド（初回は10〜20分）"
  Run cargo @("tauri", "build")
} finally { Pop-Location }

Step "成果物"
$dist = Join-Path $PSScriptRoot "dist"
New-Item -ItemType Directory -Force -Path $dist | Out-Null
$bundle = Join-Path $env:CARGO_TARGET_DIR "release\bundle"
$installers = Get-ChildItem -Path $bundle -Recurse -Include VeqSQL*.exe -ErrorAction SilentlyContinue
foreach ($f in $installers) { Copy-Item $f.FullName $dist -Force; Write-Host "インストーラ: dist\$($f.Name)" -ForegroundColor Green }
$exe = Join-Path $env:CARGO_TARGET_DIR "release\VeqSQL.exe"
if (Test-Path $exe) { Copy-Item $exe (Join-Path $dist "VeqSQL.exe") -Force; Write-Host "単体exe: dist\VeqSQL.exe" -ForegroundColor Green }
if (-not $installers -and -not (Test-Path $exe)) { Fail "成果物が見つかりません。上のエラーを確認してください。" }
Write-Host ""; Write-Host "完了しました。dist フォルダを確認してください。" -ForegroundColor Green
