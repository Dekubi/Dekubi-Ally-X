# 2026-12-07 — Rainbow reflections + larp/ReVIctory batch (uncommitted)

Built + in `Dekubi X (test).exe` (17:00). Release build, clippy, ally-gpu ambient tests OK. Full workspace test earlier (16:36 build):
all pass except flaky `xmem::a_read_by_range_waits_...` (passes 5/5 alone, file untouched) and xtask policy (the `.bak` files).

## Changed
- `ally-gpu/src/ambient.rs`:
  - reflect_light/raise: directional moment scales all channels by one luma ratio (per-channel clamp gave neon hues).
  - MiniVI b3c4e18: `GATHERED_FRAME` freshness for `bound_light` (was a once-ever bool).
  - MiniVI a86f871: chroma scrub default ON (`DEKUBI_AMBIENT_CHROMA_SCRUB=0` off), also in reflect/bound via `#define CHROMA_SCRUB`.
  - ReVIctory cfd60a5 (core only): scrub of the resolve's rough-surface specular `ROUGH_SPEC (1,160)` inside `raise`
    (new `u3` table, root constant 14 `has_rough`, `Views::rough`). Not ported: 3x3 hi3 firefly, window ceiling, `_CB` (1,168).
- `ally-gpu/src/draw.rs`: passes `ROUGH_SPEC` view for `Role::Resolve`.
- `ally-gpu/src/host/panel.rs`: COPY BACK showed bytes (c[6]) as ms; now c[5].
- `ally-gpu/src/host.rs`: larp 6308c71 tiered residency (RT/DS HIGH, UAV 0x90000000, upload/readback LOW),
  default ON unless <24 GB RAM (`DEKUBI_RESIDENCY_PRIORITY=0/1`).
- `_autotest/`: `shots.sh` + `shots.ps1` (game-window PrintWindow capture), `batch4/5/6-2026-12-07.sh`.

## Verified not applicable (no counterpart)
4aaa32d EmptyFallback (HW_RT off emits no RayQuery) and Role::Miss/Alpha stencil; larp e6a5d54/3782be1 (no by_hash tables);
663aedc CBV half (our `constant_twinned` already writes main slot); larp 0402057/1045aa3/ea831c5 (no copy-queue fence/planner),
3bf768c (no per-list root-constant cache), 81f6c0e (already no per-thread atomics), b217c7e (no titleviews), 111bb0d/0a1635a/e18ef2a
(different pipeline cache). 158fba1 STREAMLINE_PRESENT default not changed: it disables DLSS-FG probing (`streamline.rs:3826`).

## Findings
- Gemini report: `claude_notes/gemini_report_rainbow.md`. Opaque/glass `CS_RayMiss` is skipped by default (`draw.rs:5661`, `DEKUBI_RAYMISS_KEEP`),
  so `reflect_light` never runs by default; `CS_TemporalResolve*_Opaque` reflections are not hooked at all.
- Old-exe shots (`_autotest/out/shots/old-exe/`): blocky purple/green/red squares through windows/door still present.
- Legs (batch4, 420 s): base 19.0 fps; RAM ~21.5 GB end every leg (no regression, far over 16 GB goal); VRAM ~5.3/6.5 GB; 0 hangs.

## Backups
`*.bak-2026-12-07-{hue,gathered,chroma,rough,copyback,residency}` beside each file; `_backup-2026-12-07\Dekubi X (test).exe.bak-2026-12-07-prefix`;
owner saves `_backup-2026-12-07\owner-saves-before-batch6*`.

## Next
1. Read batch6 result (was running at 17:01): `_autotest/out/shots/refl-*.png` (base / spec0 / neutral0 / both0). Owner saves are restored by the script at its end;
   if it was cut off, restore from `_backup-2026-12-07\owner-saves-before-batch6`.
2. If squares remain: port the rest of cfd60a5 (hi3 firefly + `_CB` variants), then consider hooking `CS_TemporalResolve*_Opaque` or the full
   ReVIctory `ambient/` swap (Gemini: feasible, 1–2 days, needs `live` shim, 11 Roles, draw.rs hooks).
3. Move `*.bak-*` out of the repo tree before any commit (xtask policy).
