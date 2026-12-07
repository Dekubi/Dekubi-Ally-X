# 2026-12-07 — v0.1.44 step 1 (663aedc check, PSO release, heapfeed/sparse assessment)

## Done
- **ReVIctory 663aedc verified present** (no edit): `list/thin.rs` has `has_external`/`front_closed` guards (314, 552–606, 803–804, 1366), `kind == 0` only (652, 837), `DEKUBI_THIN_SPLIT` off by default; `descriptor/host.rs::constant_raw_at` (6511) always writes the main CBV slot.
- **1d disk-backed PSO release** (port of larp `pipeline/make.rs` warmed-release idea, opt-in `DEKUBI_PSO_RELEASE=1`):
  - `pipeline/make.rs`: `Pending::warmed`, `Pending::release_unasked()`, `pso_release()`, `RELEASED` + info log at powers of two; a graphics pipeline made with no draw asking is dropped when it went through the library; `Queue::push_as` refuses re-queuing warmed ones except for `REQUESTED` (a draw).
  - `pipeline/library.rs`: thread-local `VIA_LIBRARY` set in `pipeline()` on the library path; `stores()` reads+clears it (static-sampler / no-library / depth-bounds builds are never released).
  - Backups: `pipeline/make.rs.bak-2026-12-07-psorelease`, `pipeline/library.rs.bak-2026-12-07-psorelease`.

## Not done (why)
- **sparse.rs (1c) skipped:** our `hwrt.rs` allocates RT buffers per use (`create_default_buffer`, 256-B rounded/bucketed), not larp's fixed address-ranged pools; sparse needs larp `heaps.rs` + `rt.rs`/`pieces.rs` call sites we don't have. No VRAM to win; no `DEKUBI_SPARSE` switch exists.
- **heapfeed (1b) not ported:** larp `heapfeed.rs` (2,166 lines) + `staging.rs` + host copy lane + `heap_events.rs` (1,573) depend on 6 modules we lack (askwhy, cardzones, hostmem, passrec, queues, titleviews) and hook 11 places in larp's 5.2k-line `shadow.rs`; ours is 13.9k lines sharing 90/192 fns. Needs its own design pass, not a batch port.
  - Stage 3 pre-check done: larp HeapEvents table targets our exact build (BLAKE3 `b99f876b…`). 18 detours; exact-RVA collisions: `writeback` 0x4E4B670 = recomp `FLUSH_CPU_CACHE_CLWB_RVA` (alloc.rs), `material_bind` 0x4DA8BD0 = recomp `BIND_SHADER_PARAMS_RVA` (render.rs) → must be mutually exclusive with `DEKUBI_RECOMP`. `record_rebuild` 0x4F3F640: heap_sites/pool_users patches only interior (+0x4f3f871…), OK. settings_hook (0xcab0f0–0xcab420) and SunshineMenu +0x2e5b80: no overlap.

## Cleanup (same day)
- Committed batch as `8c24855` (named files, no `*.bak*`).
- Moved 109 `*.bak*`/`.helper-full` files to `_backup-2026-12-07/repo-baks/` (list: `_backup-2026-12-07/repo-baks-list.txt`).
- Split 61 top-level `#[cfg(test)] mod X {}` blocks into `<file>/X.rs` (no production change, rustfmt'd): host.rs 24,195→20,429; descriptor/host.rs 13,960→9,474; shadow.rs 13,905→10,507; draw.rs 11,759→9,585; resource.rs 11,178→7,345; watch.rs 8,565→5,380. Pre-split copies: `_backup-2026-12-07/test-split/`. ally-gpu lib tests 1,156 pass, clippy and fmt clean. Not committed.
- xtask policy still fails: allowlist lacks .ico/.rc/.manifest/.gitkeep/.claudeignore/d3d12ma .cpp/.h (unchanged).
- Next: heapfeed in a fresh session, stage by stage; guard `DEKUBI_HEAPFEED=1` against `DEKUBI_RECOMP=1` (0x4E4B670, 0x4DA8BD0).
