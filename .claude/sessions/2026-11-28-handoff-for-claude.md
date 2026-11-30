# Handoff Note for Claude — 2026-11-28

## Current State
- **Branch**: `feat/v0.1.34-dxr-wave32-vram-gate` (pushed to `origin`, **PR #4** open: https://github.com/Dekubi/Dekubi-Ally-X/pull/4).
- **Shipped binary**: `C:\Users\User\Dekubi Box Project\Dekubi X.exe` (`v0.1.34`, built clean).
- **Diagnostics binary** (separate): `C:\Users\User\Dekubi Box Project\Dekubi X (Diag).exe` + `Play Dekubi X (Capture Striped Pass).cmd` + `Take Shot Now.cmd`.
- **Live verified result (RTX 5060 8 GB, Ryzen 5 7500F, 75% 1440x808 -> 1080p FSR1)**:
  - **5.4 FPS** (`186.5 ms/frame`) at **11,556 draws/frame**, `0` pipelines stuck `being made`, `bypass=0/0/0`.
  - **Horizontal sunlit stripes: 100% FIXED** (verified live in-game).
  - VRAM: `7,679 / 6,967 MB`, RAM: `22,251 MB`.

## What Was Done Since Last Session
1. **Horizontal sunlit stripes root cause & fix (`crates/ally-shader/src/emit/lower.rs`, `wave64_tests.rs`)**:
   - Used `DEKUBI_SHOT` (`shots/shot-1561-003956`) to pinpoint two striped `2560x1440` UAV textures (`R8_UNORM` sun shadow mask + `R8G8B8A8_UNORM` cascade mask) with `y % 8 in {0..3}` white / `{4..7}` black.
   - Disassembled `cascadeshadows_rendering:CS_ShadowRenderTiledCascades*`: lane 0 runs guarded scalar moves (`v_mov_b32`) for `(tile_x, tile_y, tile_flags)` and broadcasts via `v_readfirstlane_b32`.
   - Fixed `value_uniform()` (from `VItoriaBr`) to reject guarded writes (`st.guards[bi][ii].is_some()`), non-all-lane phi predecessors, and `v_cndmask*`. Added RTX 5060 hardware regression test `guarded_lane_zero_scalar_move_is_exchanged_by_readfirstlane`.
   - Also ported `ticket` + `wave_rank` (`victory-fork` `f299fba` / `VIctory-NVIDIA` `854f57f`), half-wave `ds_bpermute_b32` (`Belobug #363`), and restored real `all_lane_blocks` guard in `mask_dword`.
2. **FPS regression fixed (`5.1 -> 0.6 -> 5.4 FPS`)**:
   - Flipped `static_samplers_kept()` in `crates/ally-gpu/src/pipeline/library.rs` to cache by default (`DEKUBI_LIBRARY_STATIC_SAMPLERS=0` to bypass).
   - Restored `DEKUBI_CARD_BUFFERS_MB=1024` in the `.cmd` launchers (eliminated 306 MB large-buffer spill).
3. **8 GB VRAM texture-block budget gate (`victory-fork` `2eade68`)**:
   - Ported `pool.rs`, `resource.rs`, `draw.rs`, `host.rs`, `shadow.rs` (`DEKUBI_POOL_GATE=1`, `DEKUBI_POOL_FULLEST=0`).
4. **New local reference repos added (outside `Dekubi-Ally-X` repo)**:
   - `C:\Users\User\Dekubi Box Project\mandy` (`ProjectLeonida/mandy`, **GPL-3.0**, `d3d12/` hits 10-13 FPS at 1440p on RTX 4060 Ti).
   - `C:\Users\User\Dekubi Box Project\GDK` (`microsoft/GDK`, kept strictly outside repo — never commit).

## Next Priorities (Open GitHub Issues)
- **#5** (Top visual priority): Dark / pitch-black shadowed areas & shaded character skin (indirect GI / ambient bounce).
- **#6**: Keep 8 GB VRAM strictly under budget in dense 11.5k-draw scenes (currently `7,679 / 6,967 MB`).
- **#7**: Streamline DLSS / Reflex / FG loads (`sl=YES`, `ffx=YES`), but no FidelityFX dispatch is intercepted yet.
- **#8**: `shadowmask:CS_TraceShadowRays_FullAdaptive` (`0xae80`) refused with `MASK_ELSEWHERE` (63/64 RT shaders translate, `invalid_dxil=0`).
- **#9**: Pipeline pieces (`DEKUBI_PIPELINE_PIECES=1`): add `PA_SU_POLY_OFFSET_*` depth bias + port latest `VIctory-NVIDIA-RT` piece commits (`da309b8`, `411a274`, `ba77355`).
- **#10**: Push FPS past 5.4 FPS (port GPU detiling, in-place constants heap, `mandy/d3d12` wait reductions).
