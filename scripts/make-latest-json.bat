@echo off
chcp 65001 >nul
setlocal
rem ============================================================
rem  公開用のzipと latest.json を作ります
rem   1) exe を VeqSQL-Free-x64-setup.zip に固める（同名のzipは上書き）
rem   2) zip のバージョン・SHA-256・サイズを latest.json に出力
rem   3) 固めたあと、元の exe は削除（downloads には zip と latest.json だけ残す）
rem
rem  使い方
rem   ・ダブルクリック: リリース\最新のみ\ホームページ\downloads\VeqSQL-Free-x64-setup.exe を対象にします
rem   ・exe をこのbatへドラッグ＆ドロップ: そのexeを対象にします
rem   ・バージョンは、引数2、または実行中の入力で指定します（例: 1.0.3）
rem  出力: 対象のexeと同じフォルダに、VeqSQL-Free-x64-setup.zip と latest.json
rem ============================================================
set "ROOT=%~dp0.."
set "TARGET=%~1"
if "%TARGET%"=="" set "TARGET=%ROOT%\リリース\最新のみ\ホームページ\downloads\VeqSQL-Free-x64-setup.exe"
if not exist "%TARGET%" (
  echo 対象のファイルが見つかりません: %TARGET%
  pause
  exit /b 1
)
set "VER=%~2"
if "%VER%"=="" set /p VER=バージョンを入力してください（例 1.0.3）: 
if "%VER%"=="" (
  echo バージョンが空です。中止します。
  pause
  exit /b 1
)
set "VQ_TARGET=%TARGET%"
set "VQ_VER=%VER%"
powershell -NoProfile -ExecutionPolicy Bypass -Command ^
  "$ErrorActionPreference = 'Stop';" ^
  "$f = Get-Item -LiteralPath $env:VQ_TARGET;" ^
  "$zip = Join-Path $f.DirectoryName ([IO.Path]::GetFileNameWithoutExtension($f.Name) + '.zip');" ^
  "if (Test-Path -LiteralPath $zip) { Remove-Item -LiteralPath $zip -Force };" ^
  "Compress-Archive -LiteralPath $f.FullName -DestinationPath $zip -CompressionLevel Optimal;" ^
  "$z = Get-Item -LiteralPath $zip;" ^
  "$h = (Get-FileHash -LiteralPath $z.FullName -Algorithm SHA256).Hash.ToLower();" ^
  "$mb = [math]::Round($z.Length / 1MB, 1).ToString([Globalization.CultureInfo]::InvariantCulture) + 'MB';" ^
  "$o = [ordered]@{ version = $env:VQ_VER; file = $z.Name; sha256 = $h; size = $mb; updated = (Get-Date).ToString('yyyy-MM-dd') };" ^
  "$json = $o | ConvertTo-Json;" ^
  "$out = Join-Path $f.DirectoryName 'latest.json';" ^
  "[IO.File]::WriteAllText($out, $json, (New-Object Text.UTF8Encoding($false)));" ^
  "Remove-Item -LiteralPath $f.FullName -Force;" ^
  "Write-Host $json; Write-Host ''; Write-Host ('zip : ' + $zip); Write-Host ('json: ' + $out); Write-Host ('削除: ' + $f.FullName)"
if errorlevel 1 (
  echo 失敗しました。exe は削除していません。
  pause
  exit /b 1
)
echo.
pause
