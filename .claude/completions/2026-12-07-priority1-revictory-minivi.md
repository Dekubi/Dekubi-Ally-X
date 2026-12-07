# 2026-12-07 — Priority 1: ReVIctory 9540d94/99f6c33/663aedc + MiniVI 0c335c9/5136689

Uncommitted. Built once for the whole batch; no tests or game run (owner: test after all is applied).

## Ported
- `descriptor/host.rs`: `tlas_marked` bitset mirrors `tlas_slots` keys; non-TLAS commits skip its lock (9540d94).
- `draw.rs`: indirect batch stays open across draws with buffer stores (`drew_stores`), closed by a title barrier;
  only with `DEKUBI_INDIRECT_BATCH=2/3` (default 1 unchanged) (9540d94).
- THIN_SPLIT (0a29302 base + 9540d94 balancing + 663aedc thin half), Opus helper, reviewed:
  `list/thin.rs`, `list.rs`, `draw.rs` `checkpoint` module. Opt-in `DEKUBI_THIN_SPLIT=1`,
  `DEKUBI_THIN_SPLIT_PARTS`, `DEKUBI_THIN_SPLIT_CHECK=1`, `DEKUBI_THIN_FOLLOW_THREADS`.
  Graphics lists only; never with EXTERNAL (DXR) ops, words translated at the call, or inside an open occlusion query; only after the front closed.
- Live RT (99f6c33): `DEKUBI_HW_RT=standby` = shaders lifted, RT paused; F1 HARDWARE RAY TRACING OFF/STANDBY/ON switches live
  when armed; paused = no AS builds, TLAS views -> empty TLAS (`hwrt.rs` `set_live`/`pause_builds`/`pause_copy`,
  `descriptor.rs` `refresh_all_tlas_views`, `host.rs` `refresh_all_tlas`); F3 shows STANDBY. Same shader cache key.
- MiniVI 5136689 (larp #1549): DirectStorage default workers `cores/2` clamped 2..=6 (4 at <=16 GB RAM); was 12 on 7500F.
- MiniVI 5136689 (larp #1585/#1436), Sonnet helper, reviewed: XMA 24-bit `Cursor::bits` fast path + `read_frame_into`
  (xaudio2/audio reuse frame buffers), APU Opus PCM scratch + lazy converter compaction, audio Voice scratch / `as_slices`
  fill / atomic `SEEN`, FFT contiguous twiddles, texture LINEAR fast path + thread-local runs + 64/128 B chunks.
- README credits: Darner, larp-amd, ReVIctory, D3D12MA (AMD, MIT).

## Not ported (why)
- 64-way sharded `opened` (ours: one exclusive `GUARDS` mutex, no gain); `tables_direct` / SlotMeta / copies epoch (no counterpart; packing costs RAM).
- COMMON->UAV skip in clamp barriers: reverted — `records == 0` path skips the dispatch, later UAV->INDIRECT transition would mismatch.
- 663aedc CBV half (no in-place commit path in ours); 143783b (already have worker scaling).
- RT auto-standby on DXR 1.1 cards: would compile/run ~1,000 RaytracingResolve shaders for RT-off players. Purge-on-pause (frees AS VRAM) not done.
- MiniVI: stream-budget pager (no subsystem), RDNA2 guard (equivalent present), quad variant (ours non-blocking), BCPack TLS (ours better),
  wait spin (CPU cost), telemetry labels; XMA IMDCT/butterflies, Dekker wakeup, block_log2 cache (unproven / little gain).

## Risks to test
- THIN_SPLIT: texture-slot ordering between parts (colored noise/flicker), may log 0 splits with `DEKUBI_THIN_BAKE=2`.
- RT standby->ON: first TLAS build race (exists today on first TLAS); paused RT keeps AS VRAM.
- ally-hle tests (apu/audio/convolve) not run; ally-formats tests passed (86/0/7) in the helper.

## Backups
`_backup-2026-12-07\batchA\`, `_backup-2026-12-07\batchB\` (incl. `Dekubi-Ally-X-merge\crates\...` from the Sonnet helper),
`crates/ally-gpu/src/{list/thin.rs,list.rs,draw.rs}.bak-2026-12-07-split`, `README.md.bak-2026-12-07`.

## Next (testing pass, new session)
1. `cargo test --workspace --locked` (>10 min; run before game legs, not during). ally-hle apu/audio/convolve untested.
2. `ollama stop`; back up owner saves/settings; `_autotest/restore_city.sh` before each leg; runner pattern `_autotest/batch3.sh`
   (`EXE="Dekubi X (test).exe"`, `autotest.sh <label> 420 --set ...`).
   Legs: base | `DEKUBI_THIN_SPLIT=1` (log line: splits; look for texture noise) | `DEKUBI_THIN_SPLIT=1 DEKUBI_THIN_SPLIT_CHECK=1` |
   `DEKUBI_TEXHEAP=1 DEKUBI_TEXTURE_POOL=0` | `DEKUBI_HW_RT=standby`. Check `dstorage: workers=6` in the log.
3. Rainbow reflections (RT off, glass doors): `DEKUBI_AMBIENT_SPECULAR=0`, `DEKUBI_PROBE_NEUTRAL=0` — needs the owner at the spot (screenshots).
4. Then plan Part B heapfeed (`docs/plans/2026-12-07-texheap-heapfeed-plan.md`).
