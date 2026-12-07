# 2026-11-30 Renderer port 1 (DEKUBI_PORT_CONSTANTS, off by default)

Why: 0.1.35 on RTX 5060 8 GB ran ~7 fps in the world: ~40 ms/frame "copies"
(~110 MB up) and ~40 ms "copying back" (~45 MB merged). Much of it is the
title's 174 MB 32-bit constants/skinning heap kept as a host copy.

What: ported trustno1-coder/VIctory-NVIDIA 9075710d + 35c57d66 (GPL-3.0).
With `DEKUBI_PORT_CONSTANTS=1` the heap is opened in place
(OpenExistingHeapFromAddress1 on a view of ours): no copy, sync or copy-back.

- `crates/ally-gpu/src/port.rs` (new, copied; env renamed, warp_turn dropped).
- `inplace.rs`: `counted`, `stretch`/`stretch_in` + test, port `forget` hook,
  `Rig` helpers and tests module `pub(crate)`.
- `shadow.rs`: `lookup`/`loose` try `port::place_for` first.
- `host.rs`: `port::copied`/`filled` counters, `port::log` in `late_line`.
- `lib.rs`: `mod port`.
- `ally-hle xmem.rs`: `LOW_RESERVATIONS`, `arrange` (fresh-only slice swap so
  the heap is one stretch of its section), `Section` now tracks page count and
  pages ever shown; test `the_32_bit_heap_gets_its_slices_in_address_order`.

Checks: clippy -D warnings clean, fmt clean, new tests pass. Pre-existing
failure (untouched file): `indirect::tests::warp_budget_saturates_...`.
Not yet measured in game: launcher `Play Dekubi X (Perf Test B).cmd`.
