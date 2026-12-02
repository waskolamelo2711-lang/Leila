@echo off
setlocal
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0Play-SandBar.ps1"
set "RC=%ERRORLEVEL%"
if not "%RC%"=="0" (
  echo.
  echo Le lancement s'est termine avec le code %RC%.
  pause
)
exit /b %RC%
