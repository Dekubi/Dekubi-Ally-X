# What's New

## 0.2.1

Dekubi X moves onto the larp codebase (`larp-*` crates, based on larp/larpcity).

- **Launcher.** Double-clicking `Dekubi X.exe` (or `larp launcher`) opens the dark-emerald launcher:
  console, resolution, upscaling, frame generation and its type (DLSS-G / MFG, FSR-FG, MVFG,
  XeSS-FG, ANR-FG, LSFG), five toggles (precompile shaders, load mods, borderless, skip intro
  movie, skip logo movies), a Last Run summary, a Pagefile shortcut, Locate game and Mod DLL.
  Every other `larp` command works as before.
- **Saves stay put.** Started as `Dekubi X.exe` with `LARP_DATA_DIR` unset, data is read from
  `%LOCALAPPDATA%\DekubiX\data` (nothing is moved or copied).
- **Update notice.** The launcher tells you when a newer release (pre-releases included) is out on
  GitHub; it never downloads or installs anything. Off with `DEKUBI_UPDATE_CHECK=0`.
- **SCSKiller** runs automatically before the title starts (`DEKUBI_SCS_AUTO=0` skips it).
- **Icon and name.** `Dekubi X.exe` carries the Dekubi X icon (also on the launcher window); the launcher, the game window caption and `--help` / `--version` say "Dekubi X" when run under that name (`Larp.exe` / `larp.exe` keep `larp`).
- **Less CPU time (AMD and Intel alike).** From upstream larp (2026-12-07): mimalloc as the allocator, warmer pipeline catalog with cached root signatures, a faster present path, deduplicated state calls, and no empty command-list submits.
- **Launcher.** New "Dynamic FPS" checkbox and "HDR / RenoDX" choice (Off, RenoDX SDR, RenoDX HDR, Native HDR10).
- Portable package: `tools\dekubi\package.ps1`.

Not in this release: Native Rust recomps, Ray tracing and Dynamic FPS toggles, the F1 menu's
"More settings" window and Mod Menu / Cheats (F5); these belong to Dekubi-Ally-X only.
