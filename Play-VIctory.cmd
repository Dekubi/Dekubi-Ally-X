@echo off
setlocal EnableExtensions DisableDelayedExpansion
if not "%~1"=="" if /i not "%~1"=="pareto-residency" (
  echo Usage: Play-VIctory.cmd pareto-residency 1>&2
  exit /b 2
)
if not defined DEKUBI_GAME_DIR set "DEKUBI_GAME_DIR=%~dp0..\GTA6.Xbox.v1.0.2.1"
if not exist "%DEKUBI_GAME_DIR%\game_scarlett_master.exe" (
  echo Set DEKUBI_GAME_DIR to your own dump folder containing game_scarlett_master.exe. 1>&2
  exit /b 2
)
set "runner=%~dp0victory-3d-rtx-pareto-residency.exe"
if not exist "%runner%" set "runner=%~dp0target\release\victory.exe"
if not exist "%runner%" (
  echo Extract the Windows release or run cargo build --release --locked -p victory. 1>&2
  exit /b 2
)
if not defined DEKUBI_AMBIENT_AIR set "DEKUBI_AMBIENT_AIR=1.5"
if not defined DEKUBI_CACHE_DIR if defined DEKUBI_HOME set "DEKUBI_CACHE_DIR=%DEKUBI_HOME%\cache-pareto"
if not defined DEKUBI_CACHE_DIR set "DEKUBI_CACHE_DIR=%LOCALAPPDATA%\VIctory\cache-pareto"
if not defined DEKUBI_TEXTURE_NO_WAIT set "DEKUBI_TEXTURE_NO_WAIT=1"
if not defined DEKUBI_RELAY set "DEKUBI_RELAY=2"
if not defined DEKUBI_WIDE_BACK set "DEKUBI_WIDE_BACK=1"
if not defined DEKUBI_CARD_REHASH_RUNS set "DEKUBI_CARD_REHASH_RUNS=1"
if not defined DEKUBI_JOIN_COPIES set "DEKUBI_JOIN_COPIES=1"
if not defined DEKUBI_INDIRECT_WINDOW set "DEKUBI_INDIRECT_WINDOW=1"
if not defined DEKUBI_RELAY_COPY set "DEKUBI_RELAY_COPY=1"
if not defined DEKUBI_CARD_STEPS set "DEKUBI_CARD_STEPS=2"
if not defined DEKUBI_INDIRECT_BATCH set "DEKUBI_INDIRECT_BATCH=2"
if not defined DEKUBI_MAP_THREADS set "DEKUBI_MAP_THREADS=1"
if not defined DEKUBI_CARD_AWAKE set "DEKUBI_CARD_AWAKE=0"
if not defined DEKUBI_SHOW_AFTER set "DEKUBI_SHOW_AFTER=1"
if not defined DEKUBI_AMBIENT set "DEKUBI_AMBIENT=0.8"
if not defined DEKUBI_THIN set "DEKUBI_THIN=1"
if not defined DEKUBI_JOIN_PARTS set "DEKUBI_JOIN_PARTS=8"
if not defined DEKUBI_UPLOAD_AHEAD set "DEKUBI_UPLOAD_AHEAD=1"
if not defined DEKUBI_LEVELS_ON_DEMAND set "DEKUBI_LEVELS_ON_DEMAND=1"
if not defined DEKUBI_CARD_BUFFERS_MIN_KB set "DEKUBI_CARD_BUFFERS_MIN_KB=64"
if not defined DEKUBI_LOG if not defined RUST_LOG set "DEKUBI_LOG=warn"
"%runner%" run "%DEKUBI_GAME_DIR%\game_scarlett_master.exe" --console series-s --execute
exit /b %errorlevel%
