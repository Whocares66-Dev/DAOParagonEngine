@echo off
setlocal
cd /d "%~dp0"
if not defined PARAGON_GAME set "PARAGON_GAME=E:\steam\steamapps\common\Dragon Age Ultimate Edition"
if not exist "%PARAGON_GAME%\bin_ship\DAOrigins.exe" (
  echo Set PARAGON_GAME to your Dragon Age Origins installation.
  pause
  exit /b 1
)
if not exist "target\release\paragon.exe" (
  echo Build Paragon first using tools\build.ps1 build --locked --release -p paragon
  pause
  exit /b 1
)
set "PARAGON_RT=1"
start "" "%~dp0target\release\paragon.exe" %*
