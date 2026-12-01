# 2026-11-30 Rebase on VIctory-NVIDIA (0.1.36)

Why: same PC/save, VIctory-NVIDIA 13.4 fps median vs Dekubi X 0.1.35 3.5-6 fps
(copy-back 1.3 MB vs 45 MB a frame). Owner chose to rebase.

What: worktree `Dekubi-Ally-X-rebase`, branch `rebase/victory-nvidia` (not
committed). trustno1 `41adb551` imported and renamed (scratchpad import_t1.py,
brand.py); Dekubi icon (embed-resource), SCSKiller, single instance; data in
`%LOCALAPPDATA%\DekubiX`. Fixed stale_switch prefix length (8 -> 7). Release
notes 0.1.36, WHATS_NEW, NOTES.toml. Root `Dekubi X.exe` is 0.1.36; 0.1.35 and
its launchers moved to `_dekubi-x-0.1.35\`.

Measured: 10-16 fps in the world (DLSS Performance, 1440).

Open: asset-policy exceptions (owner), 9 upstream clippy lints, 4 upstream test
failures, CPU preparing 45-55 ms a frame, frame gen needs HAGS on.
