# 2026-12-07 — heapfeed Stage 1 (upload staging + copy lane)

## Done
- `crates/ally-gpu/src/staging.rs` (new): larp-amd `staging.rs` port (GPL-3.0+), 16 MiB upload arenas recycled by submission fence, cut outside the user's lock (`Staging`/`Piece`/`Want`/`Made`). Adapted: `host::finished()` -> `host::submissions().1`; `upload_buffer(Pool::Upload, ..)` -> `upload_buffer_own(..)` (no pool cut: a cut shares a block resource at a nonzero offset).
- `crates/ally-gpu/src/host/copylane.rs` (new): own COPY queue + fence (separate from relay readback queue and `upq`), `CopyUp`, `Host::copy_send(number, &[CopyUp])`, `Host::behind_copies()` (signal once per batch, queue `Wait` only if fence not reached). Overlapping copies to one buffer split into ordered `ExecuteCommandLists` runs (`runs_of`, unit-tested); simpler than larp `copy_runs_core` (no covered-copy drop) — shortcut noted in code.
- `lib.rs` / `host.rs`: module declarations, `#[allow(dead_code)]` until callers land (staging: Stage 2; copylane: Stage 4 `heapfeed::send` + `behind_copies` before submission).

## Not done
- No call sites: nothing runs differently at runtime yet (zero-regression by construction).
- Ollama draft returned empty; lane written directly (~190 lines incl. docs/test).

## Checks
- `cargo clippy -p ally-gpu --all-targets --locked -D warnings`: clean.
- `cargo test -p ally-gpu --lib`: 1155 pass, 2 fail in parallel run (`pipeline::make::a_pipeline_made_ready_is_the_one_the_title_gets`, `watch::ask_holds::wait_open_done_...`), both pass alone — pre-existing flakiness, files untouched.

## Backups
`_backup-2026-12-07/heapfeed-stage1/{lib.rs,host.rs}` (HEAD versions).
