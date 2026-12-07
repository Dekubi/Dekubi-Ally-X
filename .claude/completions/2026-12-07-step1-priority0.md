# 2026-12-07 — Step 1 (Priority 0): cheats hook, ANR-FG drains/pacing, XeSS-FG hidden

## Changed
- `crates/ally-loader/src/settings_hook.rs` (new): ported hook part of ReVIctory
  `settings_hook.rs` (GPL-3.0+). Patches title settings update `+0xcab420` (15-byte head
  check) to call ours first. `DEKUBI_SETTINGS_HOOK=0` turns it off. Quality-level edit not ported.
- `crates/ally-hle/src/lib.rs`: `title_settings_hook` -> `title_cheats::update_point()` in
  `catch_unwind`. Why: F5 cheats had no executor when `DEKUBI_MOD_DLL` disabled the queue hook.
- `apps/dekubi-ally/src/run.rs`, `crates/ally-loader/src/lib.rs`: install / module.
- `crates/ally-gpu/src/anr_fg.rs`: ring of 8 allocators + per-allocator fence values (no
  full-queue drains), double SRV pairs, early return when `skip_gen`, no `cast().unwrap()`,
  waits before texture re-creation and in Drop; smoothed interval (Fritchii FrameGenPacer idea)
  + deadline hybrid sleep/spin `wait_until` instead of fixed `sleep(pace)`.
- `crates/ally-gpu/src/xess_fg.rs`: old context destroyed on swap-chain re-creation (leak).
- `apps/dekubi-ally/src/launcher.rs`, `crates/ally-gpu/src/host/menu.rs`: XeSS-FG option hidden;
  `play.rs` maps saved/CLI `xess` to `anr`.

## Not done / deferred
- Waitable DXGI swap chain + dedicated pacer thread: `chain_flags()` shared by DLSS-G/FSR/
  Streamline/ResizeBuffers; needs a test run. `hudless.rs` port deferred.
- 1d: ours `clear_air` (ambient.rs:483) lacks MiniVI 4aaa32d NaN/Inf scrub + energy cap:
  NaN passes `has > cap`, saturated blue passes luma-only cap. Not applied (read-only step).
- RECOMP crash: no recomp patch site within 4 KiB before any crash-stack frame.

## Checks
build release OK; workspace tests OK except pre-existing xtask policy test (untracked .bak files);
clippy clean; fmt clean. No game run.

## Batch 2 (same day)
- `ambient.rs` `clear_air`: NaN/Inf scrub + chroma-aware cap (partial MiniVI 4aaa32d).
- `texheap.rs` + `d3d12ma/` (D3D12MA v3.3.0 MIT, shim from Darner GPL-3.0+), `build.rs` cc step, `Cargo.toml` cc build-dep, `resource.rs` placement before committed (opt-in `DEKUBI_TEXHEAP=1`).
- `host/panel.rs`: F3 FG reading + F2 advisor see ANR-FG/LSFG.
- Autotests (5 legs, 0 crashes): hook 17.1 / anr2x 18.0 / recomp1 (14 min) 17.4 / texoff 17.8 / texon 16.8 mean fps; RAM ~21.5 GB private; texheap placed <64 textures.
- Not committed. Pending: README credit for D3D12MA/Darner, rainbow toggle test at glass doors, TEXTURE_POOL=0 A/B.
