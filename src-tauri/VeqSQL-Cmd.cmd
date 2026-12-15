@echo off
rem Run an approved VeqSQL macro without opening a window. Exit code: 0 success, 1 failure, 2 invalid arguments.
start "" /wait "%~dp0VeqSQL.exe" --run-macro %*
exit /b %errorlevel%
