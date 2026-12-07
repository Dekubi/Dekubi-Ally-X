# 2026-12-07 — heapfeed Stage 4 (send, layer writes, frame line, port default)

Stage 2b committed as `e4e8b8a`. Stage 4 is not committed yet; it is waiting for review.

## Changes
- `host.rs` `submit`: just before `batch.take_declared()`, so before `card_before`/`card_take` and before any of the submission's lists run or its fence is signalled on any of the three paths (handoff, late, sync), it calls `heapfeed::send(self, this_submission)` and then `self.behind_copies()` when `heapfeed::queued()`. This is the same spot larp uses.
- `host.rs` `write_mapped` (the single place where GPU results are put back into title memory, as larp's `our_write` is): calls `heapfeed::layer_wrote(dst, len)` after the bytes are in, on both the fast path and the piecewise path.
- `queue.rs`: query/fence values written into title memory call `heapfeed::layer_wrote` (larp `queue.rs:938`).
- `host.rs` frame log: `crate::heapfeed::line(frames)` after `upq::line`.
- `port.rs`: `resolve_port_mode(raw, adapter, fed)`. When `DEKUBI_PORT_CONSTANTS` is unset (or not 0/1) and `DEKUBI_HEAPFEED=1` without `DEKUBI_RECOMP=1`, port 1 is off. An explicit `1` still wins, and `heapfeed::asked()` then refuses the feed. New test: `resolve_port_mode_unset_is_off_when_the_heap_is_fed`.
- `lib.rs`: removed the `#[allow(dead_code)]` on `heapfeed`, because every item now has a caller.

## Not done (not asked)
Plan Stage 4 fast paths: descriptor binds against `card_buffer`, the `draw.rs` `copy_holding`/`holds` paths, and the `list.rs` copy skip. Fed buffers still bind through the fed `Shadow` the normal way.

## Verified
- `cargo test -p ally-gpu --lib`: 1163 passed, 0 failed, 67 ignored.
- `cargo clippy -p ally-gpu --all-targets -D warnings`: clean. `cargo check -p dekubi-ally`: ok.
- Not game-tested.

## Backups
`../_backup-2026-12-07/heapfeed-stage4/` (host.rs, queue.rs, port.rs, lib.rs from HEAD; watch.rs and heapfeed.rs were copied but not changed).
