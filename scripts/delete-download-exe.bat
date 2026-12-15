@echo off
chcp 65001 >nul
setlocal
rem ============================================================
rem  公開フォルダ downloads に残っている exe を削除します
rem  （zip と latest.json は残します）
rem ============================================================
set "DL=%~dp0..\リリース\最新のみ\ホームページ\downloads"
if not exist "%DL%" (
  echo フォルダが見つかりません: %DL%
  pause
  exit /b 1
)
set "FOUND=0"
for %%F in ("%DL%\*.exe") do (
  set "FOUND=1"
  del /f /q "%%~fF"
  if exist "%%~fF" (echo 削除できませんでした: %%~nxF) else (echo 削除しました: %%~nxF)
)
if "%FOUND%"=="0" echo exe はありません。
echo.
dir /b "%DL%"
echo.
pause
