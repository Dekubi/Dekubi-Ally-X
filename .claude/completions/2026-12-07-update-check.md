# 2026-12-07 — launcher update check (notify only)

Owner chose: check + notify, pre-releases included.

## Changes
- `apps/dekubi-ally/src/update.rs` (new): one request to `api.github.com/repos/Dekubi/Dekubi-Ally-X/releases?per_page=1` through Windows' own `curl.exe` (no new crate, no window, 5 s timeout, generic User-Agent `Dekubi-X-update-check`). It reads only `tag_name`, which must be a plain tag (alphanumerics plus `._-+`, at most 64 characters), and compares its numbers with `CARGO_PKG_VERSION`. Any failure is silent. It can be turned off with `DEKUBI_UPDATE_CHECK=0` or `update_check=0` in the settings file.
- `launcher.rs`: after the window shows, a thread runs the check. On a newer release (`WM_UPDATE`) the title becomes "Dekubi X <ver> - update <tag> available", and a Yes/No box asks once per release whether to open its page (`update_seen=<tag>` is saved in the settings). Nothing is downloaded or replaced.
- `main.rs`: `#[cfg(windows)] mod update;`

## Verified
- `cargo clippy -p dekubi-ally --all-targets -D warnings`: clean. `cargo test -p dekubi-ally`: 106 passed (including 2 new update tests).
- Not checked against GitHub (the live curl probe was denied here). If the repo is private or has no releases, the check gets a 404 and shows nothing.

## Backups
`../_backup-2026-12-07/update-check/` (launcher.rs, main.rs)
