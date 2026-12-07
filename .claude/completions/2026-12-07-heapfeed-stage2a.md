# 2026-12-07 — heapfeed Stage 2a (feed core, no Shadow wiring)

## Done
- `crates/ally-gpu/src/heapfeed.rs` (new, larp-amd port, GPL-3.0+): `asked()` (`DEKUBI_HEAPFEED=1`, refused with `DEKUBI_RECOMP=1`: 0x4E4B670 / 0x4DA8BD0 collision, warned once), `hooked`/`on`/`feeding`/`refused`/`made`, `fill(start, len)` (own card buffer via `uav_buffer_now` + whole-range first upload), `written` (cut by `cards_own`, upload taken outside the lock), `layer_wrote`, `cards_own`, `transient_pool`, `flipped`, `holds`, `card_buffer`, `queued`, `send(host, number)` (-> `Host::copy_send`, own-buffer pieces `retire`d), frame `line`.
- Diagnostics: `DEKUBI_HEAP_CHECK=1` byte model + flip compare (`check()`), warn line on any difference.
- `host.rs`: `fn read` -> `pub(crate)` (title read with soft views / safecopy / ReadProcessMemory fallback).
- `lib.rs`: `mod heapfeed` with `#[allow(dead_code)]` until callers land.

## Left out vs larp (why)
- `Reads`/`Follow`/per-list stale-read reports, `regions()`, `lie()` counts: need `askwhy`/`passrec`/`titleviews`/`cardzones` we lack. The flip check alone proves "no unannounced CPU write"; the per-list check (plan gate "0 stale list reads") is not ported.
- `titleviews::shown` precheck: dropped; unreadable bytes are zero-filled and counted (`FAULTED`).
- `holding`/`copy_holding`/`beside` (Shadow-returning): Stage 2b.

## Stage 2b blocker (not started)
larp's `Shadow::fed_copy` relies on things our `shadow.rs` lacks: `owned` copies (`owned_copy`, `fed`/`owned` skips in refresh/gpu_writes/update/readback, ~15 sites), `crate::regions::in_graphics_heap` (heap range known from the title hooks), the lookup `Plan` enum, and `Lines`/element grids. Our `Shadow` assumes a mapped CPU copy (`data`) everywhere. Needs a design pass, and the heap range only exists once Stage 3 hooks run, so 2b is best done with/after Stage 3.

## Stage 4 rule (from review)
`Host::behind_copies()` must run before submission `number` signals its host fence: `staging.rs` and `copylane.rs` reuse memory/lists once `submissions().1 >= number`.

## Checks
- `cargo clippy -p ally-gpu --all-targets --locked -D warnings`: clean; `--features diagnostics --lib`: clean.
- `cargo test -p ally-gpu --lib --locked`: 1159 passed, 0 failed (incl. 2 new heapfeed tests).

## Backups
`_backup-2026-12-07/heapfeed-stage2/{lib.rs,host.rs}` (HEAD `4b129a2` versions).
