# Architectural Plan: `texheap` (D3D12MA) & `heapfeed` (Title-Fed Graphics Heap)

**Target:** `Dekubi-Ally-X-merge` (v0.1.44+)
**References:** `larp-amd` (`52b2746`, GPL-3.0-or-later), `Darner` (`8f2b058`, GPL-3.0-or-later), AMD D3D12 Memory Allocator v3.3.0 (MIT).
**Authored by:** Gemini (read-only architectural design for Claude execution).

---

## Why These Two Changes First
- **`texheap` (Phase 1 — Low risk, ~1–2 h):** Replaces per-texture `CreateCommittedResource` kernel allocations (~0.31 ms each on the render thread; 72% of long-frame time in `larp-amd`'s drive capture) with placed textures in long-lived 64 MiB D3D12MA heaps, including a dedicated 4 KiB-alignment pool for small textures (<= 128 KiB).
- **`heapfeed` (Phase 2 — Medium/high complexity, staged):** Replaces `watch.rs` page guards, `shadow.rs` AVX2 byte-diffing, and GPU readback for the title's ~174 MiB graphics heap with ONE card-side default buffer fed from title-announced write ranges over the D3D12 copy queue. Major CPU preparing & RAM win.

---

## Part A: `texheap` Implementation Plan (Phase 1)

### 1. Files to Add
- `crates/ally-gpu/d3d12ma/D3D12MemAlloc.h` & `D3D12MemAlloc.cpp` — copy verbatim from `larp-amd/crates/larp-gpu/d3d12ma/` (AMD D3D12MA v3.3.0, MIT). Keep license/notice files and credit in `README.md`.
- `crates/ally-gpu/d3d12ma/shim.cpp` — port from `Darner/crates/darner-gpu/d3d12ma/shim.cpp` (or `larp-amd/crates/larp-gpu/d3d12ma/shim.cpp` + `const D3D12_CLEAR_VALUE* clear` parameter from `Darner`).
  - Rename exported C symbols to `ally_d3d12ma_create`, `ally_d3d12ma_texture`, `ally_d3d12ma_bytes`, `ally_d3d12ma_blocks`.
  - Keep 3 fixed-`BLOCK` (64 MiB) pools: `[0]` non-RT/DS, `[1]` RT/DS targets, `[2]` 4 KiB-aligned small non-RT/DS textures (`SMALL_MOST = 128 KiB`, `on_4k()`).
  - Attach `D3D12MA::Allocation*` via `SetPrivateDataInterface(PIECE, piece)` so the piece auto-returns to D3D12MA when the `ID3D12Resource` drops after GPU retirement.
- `crates/ally-gpu/src/texheap.rs` — port from `Darner/crates/darner-gpu/src/texheap.rs` (~195 lines):
  - Gate behind `DEKUBI_TEXHEAP=1` (opt-in first for A/B verification; switch to default-on once verified).
  - Pass `grow = !crate::residency::pressured()` (already exists at `crates/ally-gpu/src/residency.rs:388`).
  - Also report placed bytes/counts into `crate::cardmem::note_placed(bytes)` (`crates/ally-gpu/src/cardmem.rs:122`) and periodic power-of-two `tracing::info!` stats.

### 2. Files to Edit
- `crates/ally-gpu/Cargo.toml`: add `cc = "1"` (or workspace version if present) under `[build-dependencies]`.
- `crates/ally-gpu/build.rs`: at the end of `main()`, when `CARGO_CFG_TARGET_OS == "windows"`, emit `cargo:rerun-if-changed=d3d12ma` and compile `d3d12ma/D3D12MemAlloc.cpp` + `d3d12ma/shim.cpp` as `ally_d3d12ma` with `.cpp(true).std("c++17").include("d3d12ma").warnings(false)`.
- `crates/ally-gpu/src/lib.rs`: declare `#[cfg(windows)] mod texheap;`.
- `crates/ally-gpu/src/resource.rs` (`try_host_texture`, lines 5843–6011):
  - Keep existing `crate::pool::texture` (line 5886) and `crate::alias_rt` / `crate::poolheap` (lines 5918–5968) ahead of `texheap` so `<10 GiB` transient RT/DS aliasing is never regressed.
  - Right before `CreateCommittedResource` (line 5986), when `!reserved && d.flags & UNORDERED == 0 && crate::texheap::on()`:
    - Call `crate::texheap::texture(host, (&raw const d).cast(), initial_state, clear_value.as_ref().map(|v| std::ptr::from_ref(v).cast()))`.
    - If `Some(t)`, skip `CreateCommittedResource` and proceed to naming/residency/hot tracking.
    - If `None`, fall back transparently to `CreateCommittedResource`.

### 3. Critical Invariants & Risks (Part A)
- **NEVER place `UNORDERED` (`D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS`) textures in `texheap`:** D3D12MA pools use `ALLOCATOR_FLAG_DEFAULT_POOLS_NOT_ZEROED` and recycled pieces contain prior texture bytes, violating `DEKUBI_NOT_ZEROED` for UAVs.
- **NEVER place `reserved` textures in `texheap`:** `tiles.rs` requires `CreateReservedResource` with `64KB_UNDEFINED_SWIZZLE`.
- **Two A/B test modes:**
  1. `DEKUBI_TEXHEAP=1` (handles RT/DS, clear-value, and oversized textures that miss `pool.rs`).
  2. `DEKUBI_TEXHEAP=1 DEKUBI_TEXTURE_POOL=0` (routes ALL streamed non-UAV textures through D3D12MA's 4 KiB + 64 KiB pools; compare VRAM fragmentation & long-frame count against `pool.rs`).

---

## Part B: `heapfeed` Implementation Plan (Phase 2)

### Overview
Instead of guarding the title's ~174 MiB graphics heap with VEH read-only traps (`watch.rs`), diffing 64 KiB blocks (`shadow.rs`), and copying GPU writes back to RAM, `heapfeed`:
1. Allocates ONE GPU default buffer (`Shadow::fed`) for the graphics heap's title buffer and uploads it once (`fill()`).
2. Installs 17 title-side detours (`heap_events.rs`) that translate title write-back / flip / kick / enqueue / material / record / drawpacket / view-finish calls into `(address, len, Event)` ranges.
3. Copies announced ranges into upload staging memory (`staging.rs`) immediately on the caller's thread and queues a `CopyBufferRegion` to the D3D12 copy queue.
4. Before every GPU submission, flushes queued copies on the copy queue (`Host::copy_send`) and makes the submitting queue wait on the copy fence (`Host::behind_copies`).
5. Never overwrites GPU-only frame heaps 4 & 5 (`cards_own`), and never reads the heap back to CPU RAM.

### Staged Implementation (4 Independent, Reviewable Commits)

#### Stage 1 — Upload Staging Ring + Copy-Queue Upload Lane
- **Add `crates/ally-gpu/src/staging.rs`**: port from `larp-amd/crates/larp-gpu/src/staging.rs` (`Staging`, `Piece`, `Want`, `Made`). Allocates upload arenas **outside** the `FEED` mutex and recycles them when their submission fence completes.
- **Edit `crates/ally-gpu/src/host.rs`**: add an upload copy lane (`Host::copy_send(number, &[CopyUp])` + `Host::behind_copies(queue)`), matching `larp-amd/crates/larp-gpu/src/host.rs:6908–7068`.
  - **Note:** `Dekubi-Ally-X-merge` already has a relay readback copy queue (`host.rs:10516`). Keep upload copies on a dedicated copy queue (or cleanly separated fence counter) so upload flushes never stall on readback `WaitForSingleObject`.

#### Stage 2 — Core `heapfeed.rs` + `Shadow::fed` + `DEKUBI_HEAP_CHECK=1`
- **Add `crates/ally-gpu/src/heapfeed.rs`**: port from `larp-amd/crates/larp-gpu/src/heapfeed.rs`:
  - Gate behind `DEKUBI_HEAPFEED=1` (opt-in until verified).
  - Include `#[cfg(feature = "diagnostics")]` `DEKUBI_HEAP_CHECK=1` (CPU byte model compared at flips & list submissions) from day 1 — this is the proof mechanism that no CPU write was missed.
  - Export `hooked()`, `on()`, `written()`, `flipped()`, `cards_own()`, `transient_pool()`, `layer_wrote()`, `feeding()`, `fill()`, `holding()`, `copy_holding()`, `holds()`, `card_buffer()`, `queued()`, `send()`.
- **Edit `crates/ally-gpu/src/shadow.rs`**:
  - Add a `fed: bool` / `Shadow::fed` constructor (no `before` snapshot, no `watch.rs` tracking, no relay readback).
  - When the graphics heap's title buffer is first requested and `heapfeed::feeding(start, len)` is true, create `Shadow::fed` and call `heapfeed::fill(fed)`.
  - For any subsequent sub-range request inside `[heap_start, heap_end)`, return `heapfeed::holding(start, len)` directly.

#### Stage 2b — Design (2026-12-07): minimal GPU-only fed `Shadow`, no larp grid/plan code
Stage 2a (`eb9aa41`) holds its own card buffer; 2b makes the title's buffers in the heap resolve to it.
- **Model to copy: our in-place form (`Shadow::placed`, `DEKUBI_PORT_CONSTANTS`).** It already has `data = start` (title memory is the CPU truth), `NOT_WATCHED`, not counted in `LIVE`, and ~14 `self.place.is_some()` gates in `shadow.rs` that skip tracking/sending/fetching/comparing (1295, 1540, 4897, 5411, 5788 `gpu_writes`, 5868, 6054, 6224, 6458, 6933 `update`, 6981, 7027, 7074, 7798). A fed copy wants the same skips.
- **Shadow:** add `fed: bool`; `Shadow::fed(buffer, start, len)` = `Shadow::new(buffer, start as *mut u8, gpu, start, len)` + `NOT_WATCHED` + `LIVE` adjust as `placed`. Add `fn untracked(&self) -> bool { self.place.is_some() || self.fed }` and switch only the "nothing tracked/sent/fetched/compared" gates above to it. Gates that use the heap/bias (`offset` 5574, `buffer_gpu` assert 5524, `in_place` stat 5648) keep `place`.
- **External `in_place()` callers stay as they are** (`draw.rs:6824`, `host/card_steps.rs:570/939/1134`, `host/place.rs:468–749`): they assume the card sees title memory directly, which a fed copy does not. The CPU writes they make into title memory reach the card through `heapfeed::layer_wrote` (Stage 4, plus `watch.rs`/`queue.rs`). GPU writes stay in the card buffer (frame heaps 4/5 = `cards_own`), as in larp.
- **Heap range (replaces larp `regions::in_graphics_heap`):** `poolheap::reserved` (re-exported as `pool_reserved`) already receives every XMem reservation's flags; note flags `0x27` runs there into a `heapfeed` range list, and add `heapfeed::in_heap(at, end)`.
- **Hook point:** `shadow.rs` buffer lookup (~9036, before `crate::port::place_for`): `if heapfeed::in_heap(..) && heapfeed::feeding(..)` → `fed_for(start, len)` (one `MAKING` mutex: the first ask makes `Shadow::fed` over the heap's title buffer, `heapfeed::fill`; later asks inside it get the same `Arc`; outside it, `beside` warns once and the buffer gets a normal copy). heapfeed then keeps an `Arc<Shadow>` (`holding`/`copy_holding`) next to its card buffer.
- **Mutual exclusion:** `DEKUBI_PORT_CONSTANTS=1` claims the same memory in place → `heapfeed::asked()` refuses with port 1 on (as with `DEKUBI_RECOMP=1`). `DEKUBI_HEAP_HOOKS` (`heap_hooks.rs`): off while fed until checked (plan Stage 3 note 2).
- **Tests:** `untracked()` truth table; `fed_for` returns one `Arc` for two sub-ranges; `in_heap` joins touching `0x27` runs (as larp `in_graphics_heap`).
- **Not ported:** larp `Lines`/element grids (`on_element`), lookup `Plan` enum, `owned_copy`. Views needing another element grid keep using the generic path.

#### Stage 3 — Title-Side Detours (`heap_events.rs` + `HeapEvents` Table)
- **Port `HeapEvents` table**: extract the 17 function RVAs + struct offsets from `larp-amd/crates/larp-game/src/hooks.rs:1834` into a dedicated `crates/ally-loader/src/heap_events_table.rs` (or `apps/dekubi-ally/src/heap_events.rs`), gated strictly by the title executable's build hash / fingerprint so it never hooks an unknown binary.
- **Add `apps/dekubi-ally/src/heap_events.rs`**: port the 17 detours from `larp-amd/apps/larp/src/heap_events.rs`, installed via `ally-loader::callhook` at startup when `DEKUBI_HEAPFEED=1`.
- **Mandatory Conflict Checks Before Enabling:**
  1. **Detour RVA collisions:** Cross-check all 17 RVAs against `queue_hook.rs`, `camera_hook.rs`, `ally-recomp` (78 recomps), `heap_sites.rs`, and `SunshineMenu`'s `storymenu.dll` (`+0x2e5b80`, etc.). Any overlap must be chained or mutually excluded.
  2. **`DEKUBI_HEAP_HOOKS` (`heap_hooks.rs`) interaction:** `heap_hooks.rs` hooks the descriptor heap (27 MiB overlapping the 174 MiB frame allocator) and redirects writes through `beside_page` + `tell_watch()`. When `DEKUBI_HEAPFEED=1`, either ensure `heap_hooks` also notifies `heapfeed::layer_wrote` or explicitly disable `heap_hooks` when `heapfeed` is active during initial validation.

#### Stage 4 — GPU Consumer Fast Paths
- **`crates/ally-gpu/src/descriptor/host.rs`**: bind descriptors targeting the fed heap directly against `heapfeed::card_buffer()` with offset `addr - heap_start`.
- **`crates/ally-gpu/src/draw.rs`**: use `heapfeed::copy_holding(address, len)` / `heapfeed::holds(address, size)` on buffer bind & index/vertex/indirect fast paths.
- **`crates/ally-gpu/src/list.rs`**: skip redundant host buffer copy/refresh when src/dst is inside `heapfeed::holds()`.
- **`crates/ally-gpu/src/watch.rs` & `queue.rs`**: call `heapfeed::layer_wrote(at, len)` whenever the layer itself writes into title memory.
- **`crates/ally-gpu/src/host.rs`**: call `heapfeed::send(self, submission)` ahead of every GPU submission when `heapfeed::queued()` is true.

---

## Verification & Rollout Gates
1. **Build & Lint:** `cargo build --workspace`, `cargo test --workspace --locked`, `cargo clippy --workspace --all-targets --locked -- -D warnings`.
2. **Zero-Regression Gate:** Default flags (`DEKUBI_TEXHEAP=0`, `DEKUBI_HEAPFEED=0`) must behave identically to v0.1.43.
3. **`texheap` A/B Gate:** Measure long-frame count, VRAM, and FPS with `DEKUBI_TEXHEAP=1` (and with `DEKUBI_TEXTURE_POOL=0`). Verify no visual corruption on UAVs/RTs.
4. **`heapfeed` Correctness Gate:** Run diagnostics build with `DEKUBI_HEAPFEED=1 DEKUBI_HEAP_CHECK=1`. Must log **0 unannounced CPU writes** and **0 stale list reads** before promoting.
5. **Compatibility Gate:** Test `DEKUBI_HEAPFEED=1` alongside `DEKUBI_RECOMP=1`, `F5` Mod Menu, and `DEKUBI_MOD_DLL` (`SunshineMenu`).
