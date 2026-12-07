# 2026-12-07 — heapfeed Stage 3 (title-side heap-event hooks) + Stage 2b design

## Done
- `crates/ally-loader/src/detour.rs` (new): larp-amd `detour()` only (trampoline detour, entry bytes compared before writing; GPL-3.0+). `pub mod detour` in lib.rs.
- `crates/ally-game/src/heap_events.rs` (new): `Function`, `HeapEvents` + parts, table for build `b99f876b…` (`heap_events(hash)`). `pub mod heap_events`.
- `apps/dekubi-ally/src/heap_events.rs` (new, `#[cfg(windows)]`): larp `apps/larp/src/heap_events.rs` port, 17 detours -> `ally_gpu::heapfeed::{written, cards_own, transient_pool, flipped, hooked}`. Dropped: diagnostics hit-record/`tableslots` hooks, larp Reflex frame mark, region names (report-only).
- `apps/dekubi-ally/src/run.rs`: installs them after `settings_hook` when `heapfeed::asked()` (`DEKUBI_HEAPFEED=1`, not with `DEKUBI_RECOMP=1`).
- `crates/ally-gpu/src/lib.rs`: `pub mod heapfeed`.
- Plan: Stage 2b design section in `docs/plans/2026-12-07-texheap-heapfeed-plan.md` (fed `Shadow` modelled on our in-place form; heap range from XMem flags 0x27 via `pool_reserved`; refuse with `DEKUBI_PORT_CONSTANTS=1`).

## Verified
- All 18 table entries (17 + diagnostics hit record) match `game_scarlett_master.exe` bytes at their RVAs (offline PE read, nothing saved).
- RVA collisions vs ally-loader / ally-recomp / ally-gpu / ally-hle / app constants: only recomp 0x4E4B670 and 0x4DA8BD0 (guarded by `asked()`).
- clippy `-D warnings` clean on dekubi-ally, ally-gpu, ally-loader, ally-game (all targets).
- Tests: ally-loader + ally-game all pass; ally-gpu lib 1159/0; dekubi-ally 101 + 3 pass.

## Runtime effect
Default: none. With `DEKUBI_HEAPFEED=1` the hooks run and announce, but until 2b calls `fill` the feed drops every range (counted `DROPPED`) and `send` has no caller (Stage 4): hook overhead only, no rendering change. Not game-tested.

## Backups
`_backup-2026-12-07/heapfeed-stage3/` (ally-loader-lib.rs, ally-game-lib.rs, main.rs, run.rs, plan .md).
