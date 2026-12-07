# 2026-12-07 — heapfeed Stage 2b (fed `Shadow`)

Stage 3 committed as `7b3754d`. Stage 2b is not committed yet; it is waiting for review.

## Changes
- `heapfeed.rs`: `asked()` turns the feed down when renderer port 1 is on (`port::on()`). Port 1 is on by default on non-Ampere cards, so the feed needs `DEKUBI_PORT_CONSTANTS=0`. Heap range: `reserved()` records XMem reservations with flags `0x27`, and `in_heap()` joins them and checks that they cover the range (`covered`). Adds `FED: OnceLock<Arc<Shadow>>`, plus `keep`, `holding`, `copy_holding` and `beside`. The card buffer is rounded up to 64 KiB.
- `shadow.rs`: adds the `fed` field and `Shadow::fed` (same accounting as `placed`: not in `LIVE`, `NOT_WATCHED`, `data` = title memory). `untracked()` is now used at 13 tracking, sending, fetching and comparing gates. `Drop` returns early for a fed copy. `lookup_buffer` checks `fed_range` (larp `heap_buffer` behavior) and then `fed_for` before port 1 and the in-place path (`MAKING` lock, `fill`, `keep`).
- `poolheap.rs`: `reserved()` passes every reservation to `heapfeed::reserved` first.
- `heap_hooks.rs`: `on()` turns `DEKUBI_HEAP_HOOKS=1` down while `heapfeed::asked()`.
- Tests: `shadow/fed_tests.rs` (`untracked` truth table), plus `heapfeed` tests for `in_heap` joining runs and one `Arc` for two sub-ranges.

## Verified
- `cargo test -p ally-gpu --lib`: 1162 passed, 0 failed, 67 ignored. The first run had 1 flaky failure in `pipeline::make::a_pipeline_made_ready_is_the_one_the_title_gets`, which this change does not touch; it passed alone and on the rerun.
- `cargo clippy -p ally-gpu --all-targets -D warnings`: clean.
- Not game-tested.

## Backups
`../_backup-2026-12-07/heapfeed-stage2b/` (heapfeed.rs, shadow.rs, poolheap.rs, heap_hooks.rs)
