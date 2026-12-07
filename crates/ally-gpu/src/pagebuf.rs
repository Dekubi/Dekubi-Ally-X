//! Page-backed reserved buffers for title copies and windows outside the card
//! (ported from `Darner` `crates/darner-gpu/src/pagebuf.rs`, GPL-3.0, Modes 1 & 3).
//!
//! Activated via `DEKUBI_PAGE_BUFFERS=1` or `DEKUBI_PAGE_BUFFERS=3` (off by
//! default until A/B verified).
//!
//! - **Mode 1 (`DEKUBI_PAGE_BUFFERS=1`)**: Title buffer copies that the card
//!   had no room for whole (`DEKUBI_CARD_ALL=1`) are backed by a reserved
//!   buffer (`CreateReservedResource`) whose 64 KiB tiles are allocated lazily
//!   on the first non-zero send (`Paged::admit`) or declared GPU write
//!   (`Paged::declare`). Zero tiles stay unmapped (tiled resources tier 2
//!   reads unmapped tiles as zeros).
//! - **Mode 3 (`DEKUBI_PAGE_BUFFERS=3`)**: Keeps mode 1 for refused buffer
//!   copies AND backs windows outside the card (`window_room_for` refused)
//!   with **one side** (`make_direct` + `CardCpu::Lazy`): tiles come from
//!   64 MiB PC-memory (`L0` write-back) heaps, each with one placed CPU-mapped
//!   buffer over the whole heap (`Heap::cpu`). Refreshes write non-zero title
//!   bytes straight into the tile (`Paged::write_direct`) — no committed CPU
//!   mirror, no sends, and no copy list — and batch `UpdateTileMappings` ahead
//!   of the next submission's send list. If a shader is ever declared to write
//!   a direct window, `Shadow::end_direct` commits its lazy mirror and switches
//!   it to two-sided mode cleanly.
//! - **`DEKUBI_PAGE_PACK=1`** (ported from Darner `538c9e7`): allocates tiles
//!   from the fullest heaps first so emptier heaps drain and return whole.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::core::Interface;

/// The card's tile size: 64 KiB.
pub(crate) const TILE: u64 = 64 << 10;

/// Tiles in one heap of the pool (64 MiB).
const HEAP_TILES: u32 = 1024;
const HEAP_BYTES: u64 = HEAP_TILES as u64 * TILE;

/// Counters since start:
/// 0 buffers alive; 1 nominal bytes whole; 2 mapped tile bytes on card;
/// 3 mapped tile bytes in PC memory; 4 pool heap bytes on card;
/// 5 pool heap bytes in PC memory; 6 `UpdateTileMappings` calls;
/// 7 `UpdateTileMappings` microseconds; 8 buffers made; 9 fallbacks;
/// 10 tiles given for sent bytes; 11 tiles given for declared card writes;
/// 12 zero tiles left empty at send; 13 tiles past pool limits;
/// 14..=19 reserved (mode 2);
/// 20 mode 3 tiles given by direct refreshes; 21 bytes written straight in;
/// 22 direct tiles mapped on queue; 23 windows that left direct mode;
/// 24 freed bytes kept; 25 bytes sent up for windows.
pub(crate) static STATS: [AtomicU64; 26] = [const { AtomicU64::new(0) }; 26];

/// Classification of a paged buffer for reporting.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Class {
    /// A copy of a title buffer the card had no room for whole.
    Refused = 0,
    /// A window of title memory outside buffers.
    Windows = 1,
}

const CLASSES: usize = 2;

/// By [`Class`]: buffers alive, nominal bytes whole, card tile bytes, PC tile bytes.
static BY_CLASS: [[AtomicU64; 4]; CLASSES] = [const { [const { AtomicU64::new(0) }; 4] }; CLASSES];

/// Switch: `0` off (default), `1` refused copies only, `3` refused copies +
/// direct-mapped windows (`DEKUBI_PAGE_BUFFERS`).
pub(crate) fn mode() -> u8 {
    static MODE: OnceLock<u8> = OnceLock::new();
    *MODE.get_or_init(|| {
        match std::env::var("DEKUBI_PAGE_BUFFERS")
            .ok()
            .as_deref()
            .map(str::trim)
        {
            Some("3") => 3,
            Some("1") => 1,
            _ => 0,
        }
    })
}

/// Whether page buffers are active (mode 1 or 3 on a Tiled Resources Tier 2+ adapter).
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let mode = mode();
        if mode == 0 {
            return false;
        }
        let Some(host) = crate::host::host() else {
            return false;
        };
        let tier = tier(&host.device);
        let on = tier >= 2;
        tracing::info!(
            tier,
            on,
            mode,
            floor_kb = floor() >> 10,
            card_mb = card_most() >> 20,
            pack = pack_heaps(),
            "page buffers (Darner): DEKUBI_PAGE_BUFFERS={mode} ({})",
            if mode == 3 {
                "refused copies + direct-mapped windows in PC tiles"
            } else {
                "refused copies only"
            }
        );
        on
    })
}

/// Mode 3 active: refused copies + direct-mapped windows.
pub(crate) fn three() -> bool {
    on() && mode() >= 3
}

/// Adapter Tiled Resources tier (`0` if unsupported or query failed).
pub(crate) fn tier(device: &ID3D12Device) -> i32 {
    let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS::default();
    // SAFETY: plain capability query into struct of matching size.
    let asked = unsafe {
        device.CheckFeatureSupport(
            D3D12_FEATURE_D3D12_OPTIONS,
            (&raw mut options).cast(),
            size_of_val(&options) as u32,
        )
    };
    if asked.is_ok() {
        options.TiledResourcesTier.0
    } else {
        0
    }
}

/// Minimum buffer size eligible for paging (`DEKUBI_PAGE_BUFFERS_MIN_KB`, default 1 MiB).
pub(crate) fn floor() -> u64 {
    static BYTES: OnceLock<u64> = OnceLock::new();
    *BYTES.get_or_init(|| {
        std::env::var("DEKUBI_PAGE_BUFFERS_MIN_KB")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .map_or(1 << 20, |kb| kb.max(64).saturating_mul(1024))
    })
}

/// Maximum card-local heap bytes for the tile pool (`DEKUBI_PAGE_BUFFERS_MB`, default 2048 MiB).
fn card_most() -> u64 {
    static MOST: OnceLock<u64> = OnceLock::new();
    *MOST.get_or_init(|| {
        std::env::var("DEKUBI_PAGE_BUFFERS_MB")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .map_or(2048 << 20, |mb| mb << 20)
    })
}

/// Whether a declared GPU write gives memory to every tile (`DEKUBI_PAGE_BUFFERS_WRITTEN=all`)
/// or only the declared range (default).
pub(crate) fn whole_when_written() -> bool {
    static ALL: OnceLock<bool> = OnceLock::new();
    *ALL.get_or_init(|| std::env::var_os("DEKUBI_PAGE_BUFFERS_WRITTEN").is_some_and(|v| v == "all"))
}

/// Whether tiles may come from PC-memory heaps (`DEKUBI_PAGE_BUFFERS_PC=0` disables).
fn pc_tiles() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::toggled!("DEKUBI_PAGE_BUFFERS_PC"))
}

/// `DEKUBI_PAGE_PACK=1`: allocate tiles from the fullest heaps first so emptier
/// heaps drain and return whole (Darner `538c9e7`).
fn pack_heaps() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("DEKUBI_PAGE_PACK").is_some_and(|v| v == "1"))
}

/// Whether every byte of `bytes` is zero.
pub(crate) fn zeros(bytes: &[u8]) -> bool {
    // SAFETY: any bytes are valid `u64` words; unaligned ends checked as bytes.
    let (head, words, tail) = unsafe { bytes.align_to::<u64>() };
    head.iter().all(|&b| b == 0) && words.iter().all(|&w| w == 0) && tail.iter().all(|&b| b == 0)
}

/// One 64 MiB heap in the tile pool and its sorted, non-touching free tile runs.
struct Heap {
    heap: ID3D12Heap,
    free: Vec<(u32, u32)>,
    card: bool,
    /// Mode 3 PC heap: base pointer of `_placed` buffer mapped over the whole heap.
    cpu: usize,
    _placed: Option<ID3D12Resource>,
}

// SAFETY: `ID3D12Heap` and `ID3D12Resource` are free-threaded; `Heap` is guarded by `POOL`.
unsafe impl Send for Heap {}

impl Heap {
    fn free_tiles(&self) -> u32 {
        self.free.iter().map(|run| run.1).sum()
    }
}

static POOL: Mutex<Vec<Option<Heap>>> = Mutex::new(Vec::new());

struct Run {
    place: usize,
    heap: ID3D12Heap,
    first: u32,
    tiles: u32,
    card: bool,
    cpu: usize,
}

/// Places a CPU-mapped buffer over the whole of a 64 MiB PC-memory heap so
/// Mode 3 refreshes can write straight into its tiles.
fn placed_over(device: &ID3D12Device, heap: &ID3D12Heap) -> Option<(ID3D12Resource, *mut u8)> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: HEAP_BYTES,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let mut placed: Option<ID3D12Resource> = None;
    let mut data = std::ptr::null_mut();
    // SAFETY: live 64 MiB L0 write-back heap; placed buffer maps its full range.
    let made = unsafe {
        device
            .CreatePlacedResource(
                heap,
                0,
                &raw const desc,
                D3D12_RESOURCE_STATE_COMMON,
                None,
                &mut placed,
            )
            .and_then(|()| {
                let b = placed.as_ref().ok_or_else(windows::core::Error::empty)?;
                b.Map(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }), Some(&mut data))
            })
    };
    match made {
        Ok(()) if !data.is_null() => Some((placed?, data.cast())),
        Ok(()) => None,
        Err(e) => {
            static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if !SAID.swap(true, Ordering::Relaxed) {
                tracing::warn!(
                    error = %e,
                    "page buffers: could not map placed buffer over PC heap; windows fall back to whole"
                );
            }
            None
        }
    }
}

fn make_heap(device: &ID3D12Device, card: bool) -> Option<ID3D12Heap> {
    let properties = if card {
        D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        }
    } else {
        D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_CUSTOM,
            CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_WRITE_BACK,
            MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
            ..Default::default()
        }
    };
    let desc = D3D12_HEAP_DESC {
        SizeInBytes: HEAP_BYTES,
        Properties: properties,
        Alignment: 0,
        Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
    };
    let mut made: Option<ID3D12Heap> = None;
    // SAFETY: plain heap creation on live device.
    if let Err(e) = unsafe { device.CreateHeap::<ID3D12Heap>(&raw const desc, &raw mut made) } {
        tracing::warn!(error = %e, card, "page buffers: CreateHeap failed");
        return None;
    }
    let heap = made?;
    STATS[if card { 4 } else { 5 }].fetch_add(HEAP_BYTES, Ordering::Relaxed);
    Some(heap)
}

fn card_room() -> bool {
    if STATS[4].load(Ordering::Relaxed) + HEAP_BYTES > card_most() {
        return false;
    }
    match crate::host::host().and_then(|h| h.video_memory()) {
        Some([budget, used, ..]) => used + HEAP_BYTES <= crate::shadow::copy_line(budget),
        None => true,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Where {
    Any,
    Direct,
}

fn take(
    device: &ID3D12Device,
    count: u32,
    room: &dyn Fn() -> bool,
    must: bool,
) -> Option<Vec<Run>> {
    take_from(device, count, room, must, Where::Any)
}

fn take_from(
    device: &ID3D12Device,
    count: u32,
    room: &dyn Fn() -> bool,
    must: bool,
    place: Where,
) -> Option<Vec<Run>> {
    let mut pool = POOL.lock().unwrap_or_else(|e| e.into_inner());
    let mut runs: Vec<Run> = Vec::new();
    let mut left = count;
    let cut = |h: &mut Heap, place: usize, left: &mut u32, runs: &mut Vec<Run>| {
        while *left > 0 {
            let Some(&(start, tiles)) = h.free.first() else {
                break;
            };
            let part = tiles.min(*left);
            runs.push(Run {
                place,
                heap: h.heap.clone(),
                first: start,
                tiles: part,
                card: h.card,
                cpu: h.cpu,
            });
            if part == tiles {
                h.free.remove(0);
            } else {
                h.free[0] = (start + part, tiles - part);
            }
            *left -= part;
        }
    };
    let fresh = |pool: &mut Vec<Option<Heap>>, card: bool| -> Option<usize> {
        let heap = make_heap(device, card)?;
        let (placed, cpu) = match (!card && (three() || place == Where::Direct))
            .then(|| placed_over(device, &heap))
            .flatten()
        {
            Some((placed, cpu)) => (Some(placed), cpu as usize),
            None => (None, 0),
        };
        let heap = Heap {
            heap,
            free: vec![(0, HEAP_TILES)],
            card,
            cpu,
            _placed: placed,
        };
        Some(match pool.iter().position(Option::is_none) {
            Some(slot) => {
                pool[slot] = Some(heap);
                slot
            }
            None => {
                pool.push(Some(heap));
                pool.len() - 1
            }
        })
    };
    for stage in 0..5 {
        if left == 0 {
            break;
        }
        let allowed_stage = match place {
            Where::Any => true,
            Where::Direct => matches!(stage, 2 | 3),
        };
        if !allowed_stage {
            continue;
        }
        match stage {
            0 | 2 => {
                let card = stage == 0;
                let fits: Vec<(usize, u32)> = (0..pool.len())
                    .filter_map(|at| {
                        let h = pool[at]
                            .as_ref()
                            .filter(|h| h.card == card && (place != Where::Direct || h.cpu != 0))?;
                        Some((at, h.free_tiles()))
                    })
                    .collect();
                for at in heap_order(fits, pack_heaps()) {
                    if let Some(h) = pool[at].as_mut() {
                        cut(h, at, &mut left, &mut runs);
                    }
                }
            }
            1 | 3 | 4 => {
                let card = stage != 3;
                while left > 0 {
                    let allowed = match stage {
                        1 => room(),
                        3 => pc_tiles(),
                        _ => must,
                    };
                    if !allowed {
                        break;
                    }
                    let Some(at) = fresh(&mut pool, card) else {
                        break;
                    };
                    if place == Where::Direct && pool[at].as_ref().is_some_and(|h| h.cpu == 0) {
                        break;
                    }
                    if stage == 4 {
                        STATS[13].fetch_add(u64::from(left.min(HEAP_TILES)), Ordering::Relaxed);
                    }
                    if let Some(h) = pool[at].as_mut() {
                        cut(h, at, &mut left, &mut runs);
                    }
                }
            }
            _ => {}
        }
    }
    if left > 0 {
        let back: Vec<(usize, u32, u32)> =
            runs.iter().map(|r| (r.place, r.first, r.tiles)).collect();
        drop(runs);
        give_back_locked(&mut pool, &back);
        return None;
    }
    Some(runs)
}

fn heap_order(mut fits: Vec<(usize, u32)>, pack: bool) -> Vec<usize> {
    if pack {
        fits.retain(|&(_, free)| free > 0);
        fits.sort_by_key(|&(at, free)| (free, at));
    }
    fits.into_iter().map(|(at, _)| at).collect()
}

fn give_back(runs: &[(usize, u32, u32)]) {
    let mut pool = POOL.lock().unwrap_or_else(|e| e.into_inner());
    give_back_locked(&mut pool, runs);
}

fn give_back_locked(pool: &mut [Option<Heap>], runs: &[(usize, u32, u32)]) {
    let mut places: Vec<usize> = Vec::new();
    for &(place, first, tiles) in runs {
        if let Some(Some(h)) = pool.get_mut(place) {
            h.free.push((first, tiles));
            if !places.contains(&place) {
                places.push(place);
            }
        }
    }
    for place in places {
        let Some(h) = pool[place].as_mut() else {
            continue;
        };
        h.free.sort_unstable();
        let mut joined: Vec<(u32, u32)> = Vec::with_capacity(h.free.len());
        for &(from, tiles) in &h.free {
            match joined.last_mut() {
                Some(last) if last.0 + last.1 == from => last.1 += tiles,
                _ => joined.push((from, tiles)),
            }
        }
        h.free = joined;
        let card = h.card;
        if h.free_tiles() == HEAP_TILES
            && pool.iter().flatten().filter(|o| o.card == card).count() > 1
        {
            pool[place] = None;
            STATS[if card { 4 } else { 5 }].fetch_sub(HEAP_BYTES, Ordering::Relaxed);
        }
    }
}

const NOWHERE: u32 = u32::MAX;

fn pack(place: usize, tile: u32) -> u32 {
    debug_assert!(tile < HEAP_TILES && place < (1 << 22));
    ((place as u32) << 10) | tile
}

fn unpack(at: u32) -> (usize, u32) {
    ((at >> 10) as usize, at & (HEAP_TILES - 1))
}

fn count_tile(class: usize, card: bool, add: bool) {
    let (stat, by) = (
        &STATS[if card { 2 } else { 3 }],
        &BY_CLASS[class][if card { 2 } else { 3 }],
    );
    if add {
        stat.fetch_add(TILE, Ordering::Relaxed);
        by.fetch_add(TILE, Ordering::Relaxed);
    } else {
        stat.fetch_sub(TILE, Ordering::Relaxed);
        by.fetch_sub(TILE, Ordering::Relaxed);
    }
}

fn bit(set: &[u64], i: u32) -> bool {
    set[(i / 64) as usize] & (1 << (i % 64)) != 0
}

fn set_bit(set: &mut [u64], i: u32) {
    set[(i / 64) as usize] |= 1 << (i % 64);
}

fn clear_bit(set: &mut [u64], i: u32) {
    set[(i / 64) as usize] &= !(1 << (i % 64));
}

struct State {
    mapped: Vec<u64>,
    forced: Vec<u64>,
    card: Vec<u64>,
    at: Vec<u32>,
    /// Mode 3 direct window: CPU pointer for each tile (0 = unmapped).
    cpu: Vec<usize>,
    /// Mode 3 direct window: newly allocated tiles pending `UpdateTileMappings`.
    pending: Vec<u32>,
}

/// Tile-mapping plan executed on the queue ahead of the send list (`Host::card_record`).
#[derive(Default, Debug, PartialEq, Eq)]
pub(crate) struct Plan {
    /// Mode 1/3 two-sided tiles that need fresh heap tiles allocated and mapped.
    pub(crate) fresh: Vec<u32>,
    /// Mode 3 direct-window tiles already allocated & written by CPU, needing `UpdateTileMappings`.
    pub(crate) direct: Vec<u32>,
}

impl Plan {
    pub(crate) fn is_empty(&self) -> bool {
        self.fresh.is_empty() && self.direct.is_empty()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Part,
    Whole,
    Skip,
}

/// Per-buffer tile table for a reserved buffer.
pub(crate) struct Paged {
    size: u64,
    tiles: u32,
    state: Mutex<State>,
    given: AtomicU32,
    class: usize,
    /// Mode 3: CPU writes straight into PC tiles until a shader write is declared.
    direct: std::sync::atomic::AtomicBool,
    /// Mode 3: shared by `write_direct`, exclusive by `end_direct`.
    gate: std::sync::RwLock<()>,
}

impl Paged {
    fn new(size: u64, class: Class) -> Paged {
        let tiles = size.div_ceil(TILE) as u32;
        let words = (tiles as usize).div_ceil(64);
        let bits = || vec![0u64; words];
        STATS[0].fetch_add(1, Ordering::Relaxed);
        STATS[1].fetch_add(size, Ordering::Relaxed);
        BY_CLASS[class as usize][0].fetch_add(1, Ordering::Relaxed);
        BY_CLASS[class as usize][1].fetch_add(size, Ordering::Relaxed);
        Paged {
            size,
            tiles,
            state: Mutex::new(State {
                mapped: bits(),
                forced: bits(),
                card: bits(),
                at: vec![NOWHERE; tiles as usize],
                cpu: Vec::new(),
                pending: Vec::new(),
            }),
            given: AtomicU32::new(0),
            class: class as usize,
            direct: std::sync::atomic::AtomicBool::new(false),
            gate: std::sync::RwLock::new(()),
        }
    }

    fn span(&self, tile: u32) -> (usize, usize) {
        (
            (u64::from(tile) * TILE) as usize,
            ((u64::from(tile) + 1) * TILE).min(self.size) as usize,
        )
    }

    /// Declares GPU writes to `[from, to)` and returns byte ranges of unmapped
    /// tiles that must be forced into memory before the writing list runs.
    pub(crate) fn declare(&self, from: usize, to: usize) -> Vec<(usize, usize)> {
        let whole = whole_when_written();
        let to = to.min(self.size as usize);
        if from >= to {
            return Vec::new();
        }
        let (first, last) = if whole {
            (0, self.tiles - 1)
        } else {
            ((from as u64 / TILE) as u32, ((to as u64 - 1) / TILE) as u32)
        };
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut out: Vec<(usize, usize)> = Vec::new();
        for tile in first..=last {
            if bit(&state.mapped, tile) || bit(&state.forced, tile) {
                continue;
            }
            set_bit(&mut state.forced, tile);
            let (a, b) = self.span(tile);
            match out.last_mut() {
                Some(last) if last.1 == a => last.1 = b,
                _ => out.push((a, b)),
            }
        }
        out
    }

    /// Filters/widens dirty `ranges` for a two-sided paged buffer: leaves
    /// all-zero unmapped tiles unmapped, widens newly mapped tiles to full
    /// 64 KiB spans, and returns the tile-mapping [`Plan`].
    ///
    /// # Safety
    /// `data` must be readable for `self.size` bytes when `ranges` is non-empty.
    pub(crate) unsafe fn admit(
        &self,
        ranges: &[(usize, usize)],
        data: *const u8,
    ) -> (Vec<(usize, usize)>, Plan) {
        let mut out: Vec<(usize, usize)> = Vec::with_capacity(ranges.len());
        let mut plan = Plan::default();
        if ranges.is_empty() {
            return (out, plan);
        }
        let mut push = |a: usize, b: usize| match out.last_mut() {
            Some(last) if last.1 >= a => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        };
        // SAFETY: caller guarantees `data` is readable for `self.size`.
        let bytes = |a: usize, b: usize| unsafe { std::slice::from_raw_parts(data.add(a), b - a) };
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut decided: Option<(u32, Verdict)> = None;
        for &(from, to) in ranges {
            let to = to.min(self.size as usize);
            if from >= to {
                continue;
            }
            for tile in (from as u64 / TILE) as u32..=((to as u64 - 1) / TILE) as u32 {
                let (a, b) = self.span(tile);
                let (pa, pb) = (from.max(a), to.min(b));
                let verdict = match decided {
                    Some((t, verdict)) if t == tile => {
                        if verdict == Verdict::Part {
                            push(pa, pb);
                        }
                        continue;
                    }
                    _ if !bit(&state.mapped, tile) => {
                        let forced = bit(&state.forced, tile);
                        if forced || !zeros(bytes(a, b)) {
                            clear_bit(&mut state.forced, tile);
                            set_bit(&mut state.mapped, tile);
                            plan.fresh.push(tile);
                            STATS[if forced { 11 } else { 10 }].fetch_add(1, Ordering::Relaxed);
                            Verdict::Whole
                        } else {
                            STATS[12].fetch_add(1, Ordering::Relaxed);
                            Verdict::Skip
                        }
                    }
                    _ => Verdict::Part,
                };
                match verdict {
                    Verdict::Part => push(pa, pb),
                    Verdict::Whole => push(a, b),
                    Verdict::Skip => {}
                }
                decided = Some((tile, verdict));
            }
        }
        self.given
            .fetch_add(plan.fresh.len() as u32, Ordering::Relaxed);
        (out, plan)
    }

    /// Executes `plan`'s `UpdateTileMappings` calls on `queue` ahead of the send list.
    pub(crate) fn map(
        &self,
        queue: &ID3D12CommandQueue,
        device: &ID3D12Device,
        buffer: &ID3D12Resource,
        plan: &Plan,
    ) -> bool {
        if !plan.direct.is_empty() {
            self.map_direct(queue, buffer, &plan.direct);
        }
        self.map_fresh(queue, device, buffer, &plan.fresh)
    }

    fn map_onto(
        &self,
        queue: &ID3D12CommandQueue,
        buffer: &ID3D12Resource,
        tiles: &[u32],
        runs: &[Run],
    ) {
        let mut at = 0usize;
        let mut i = 0;
        while i < runs.len() {
            let heap = &runs[i].heap;
            let mut starts: Vec<u32> = Vec::new();
            let mut counts: Vec<u32> = Vec::new();
            let mut total = 0usize;
            while i < runs.len() && runs[i].heap.as_raw() == heap.as_raw() {
                starts.push(runs[i].first);
                counts.push(runs[i].tiles);
                total += runs[i].tiles as usize;
                i += 1;
            }
            let (coordinates, sizes) = regions(&tiles[at..at + total]);
            at += total;
            let flags = vec![D3D12_TILE_RANGE_FLAG_NONE; starts.len()];
            let began = std::time::Instant::now();
            // SAFETY: live reserved buffer and live pool heap; total tiles match.
            unsafe {
                queue.UpdateTileMappings(
                    buffer,
                    coordinates.len() as u32,
                    Some(coordinates.as_ptr()),
                    Some(sizes.as_ptr()),
                    heap,
                    starts.len() as u32,
                    Some(flags.as_ptr()),
                    Some(starts.as_ptr()),
                    Some(counts.as_ptr()),
                    D3D12_TILE_MAPPING_FLAG_NONE,
                );
            }
            STATS[6].fetch_add(1, Ordering::Relaxed);
            STATS[7].fetch_add(began.elapsed().as_micros() as u64, Ordering::Relaxed);
            crate::host::tiles_mapped_on(queue);
        }
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = tiles.iter();
        for run in runs {
            for k in 0..run.tiles {
                let Some(&tile) = next.next() else {
                    break;
                };
                state.at[tile as usize] = pack(run.place, run.first + k);
                if run.card {
                    set_bit(&mut state.card, tile);
                } else {
                    clear_bit(&mut state.card, tile);
                }
                count_tile(self.class, run.card, true);
            }
        }
    }

    fn map_fresh(
        &self,
        queue: &ID3D12CommandQueue,
        device: &ID3D12Device,
        buffer: &ID3D12Resource,
        tiles: &[u32],
    ) -> bool {
        if tiles.is_empty() {
            return true;
        }
        let Some(runs) = take(device, tiles.len() as u32, &card_room, true) else {
            static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if !SAID.swap(true, Ordering::Relaxed) {
                tracing::error!(
                    tiles = tiles.len(),
                    "page buffers: out of tile memory for buffer copy; shaders read zeros"
                );
            }
            return false;
        };
        let mut tiles: Vec<u32> = tiles.to_vec();
        tiles.sort_unstable();
        self.map_onto(queue, buffer, &tiles, &runs);
        true
    }

    /// Mode 3: whether the CPU writes straight into this buffer's PC tiles.
    pub(crate) fn is_direct(&self) -> bool {
        self.direct.load(Ordering::Acquire)
    }

    /// Mode 3: copies title memory `[from, to)` straight into the buffer's PC
    /// tiles, allocating new tiles only for non-zero unmapped tiles and queuing
    /// them for `UpdateTileMappings` before the next submission.
    /// Returns `None` if the buffer has left direct mode.
    pub(crate) fn write_direct(
        &self,
        device: &ID3D12Device,
        from: usize,
        to: usize,
        title: usize,
    ) -> Option<u32> {
        thread_local! {
            static SCRATCH: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        let _gate = self.gate.read().unwrap_or_else(|e| e.into_inner());
        if !self.direct.load(Ordering::Acquire) {
            return None;
        }
        let to = to.min(self.size as usize);
        if from >= to {
            return Some(0);
        }
        let (first, last) = ((from as u64 / TILE) as u32, ((to as u64 - 1) / TILE) as u32);
        let mut copies: Vec<(usize, usize, usize)> = Vec::new();
        let mut holes: Vec<u32> = Vec::new();
        {
            let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            for tile in first..=last {
                let (a, b) = self.span(tile);
                let (pa, pb) = (from.max(a), to.min(b));
                match state.cpu.get(tile as usize).copied().unwrap_or(0) {
                    0 => holes.push(tile),
                    cpu => copies.push((cpu + (pa - a), title + pa, pb - pa)),
                }
            }
        }
        let mut given = 0u32;
        if !holes.is_empty() {
            let want: Vec<u32> = SCRATCH.with_borrow_mut(|scratch| {
                holes
                    .iter()
                    .copied()
                    .filter(|&tile| {
                        let (a, b) = self.span(tile);
                        let (pa, pb) = (from.max(a), to.min(b));
                        scratch.resize(pb - pa, 0);
                        crate::host::copy_mapped(
                            scratch.as_mut_ptr(),
                            (title + pa) as *const u8,
                            pb - pa,
                            false,
                        );
                        !zeros(scratch)
                    })
                    .collect()
            });
            if !want.is_empty() {
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                let mut need: Vec<u32> = Vec::with_capacity(want.len());
                for tile in want {
                    match state.cpu[tile as usize] {
                        0 => need.push(tile),
                        cpu => {
                            let (a, b) = self.span(tile);
                            let (pa, pb) = (from.max(a), to.min(b));
                            copies.push((cpu + (pa - a), title + pa, pb - pa));
                        }
                    }
                }
                if !need.is_empty() {
                    match take_from(device, need.len() as u32, &|| false, false, Where::Direct) {
                        Some(runs) => {
                            let mut next = need.iter();
                            for run in &runs {
                                for k in 0..run.tiles {
                                    let Some(&tile) = next.next() else {
                                        break;
                                    };
                                    let (a, b) = self.span(tile);
                                    let cpu = run.cpu + (run.first + k) as usize * TILE as usize;
                                    state.at[tile as usize] = pack(run.place, run.first + k);
                                    state.cpu[tile as usize] = cpu;
                                    set_bit(&mut state.mapped, tile);
                                    clear_bit(&mut state.card, tile);
                                    state.pending.push(tile);
                                    count_tile(self.class, false, true);
                                    copies.push((cpu, title + a, b - a));
                                    given += 1;
                                }
                            }
                        }
                        None => {
                            static SAID: std::sync::atomic::AtomicBool =
                                std::sync::atomic::AtomicBool::new(false);
                            if !SAID.swap(true, Ordering::Relaxed) {
                                tracing::error!(
                                    tiles = need.len(),
                                    "page buffers: out of PC tile memory for direct window; shaders read zeros"
                                );
                            }
                        }
                    }
                }
            }
        }
        let mut bytes = 0u64;
        for (dst, src, n) in copies {
            crate::host::copy_mapped(dst as *mut u8, src as *const u8, n, false);
            bytes += n as u64;
        }
        if given != 0 {
            self.given.fetch_add(given, Ordering::Relaxed);
            STATS[20].fetch_add(u64::from(given), Ordering::Relaxed);
        }
        STATS[21].fetch_add(bytes, Ordering::Relaxed);
        Some(given)
    }

    /// Mode 3: drains newly allocated direct-window tiles pending queue mapping.
    pub(crate) fn take_pending(&self) -> Vec<u32> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut tiles = std::mem::take(&mut state.pending);
        drop(state);
        tiles.sort_unstable();
        tiles.dedup();
        tiles
    }

    /// Mode 3: transitions the buffer out of direct mode (waiting for any
    /// in-flight `write_direct`). Returns `true` if it was previously direct.
    pub(crate) fn end_direct(&self) -> bool {
        let _gate = self.gate.write().unwrap_or_else(|e| e.into_inner());
        let was = self.direct.swap(false, Ordering::AcqRel);
        if was {
            STATS[23].fetch_add(1, Ordering::Relaxed);
        }
        was
    }

    pub(crate) fn sent(&self, ranges: &[(usize, usize)]) {
        if self.class == Class::Windows as usize {
            STATS[25].fetch_add(
                ranges.iter().map(|&(a, b)| (b - a) as u64).sum::<u64>(),
                Ordering::Relaxed,
            );
        }
    }

    fn map_direct(&self, queue: &ID3D12CommandQueue, buffer: &ID3D12Resource, tiles: &[u32]) {
        let pairs: Vec<(u32, u32)> = {
            let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            tiles
                .iter()
                .map(|&tile| (tile, state.at[tile as usize]))
                .collect()
        };
        let mapped = Self::map_pairs(queue, buffer, &pairs);
        STATS[22].fetch_add(mapped, Ordering::Relaxed);
    }

    fn map_pairs(queue: &ID3D12CommandQueue, buffer: &ID3D12Resource, pairs: &[(u32, u32)]) -> u64 {
        let mut runs: Vec<(usize, u32, u32, u32)> = Vec::new();
        for &(tile, at) in pairs {
            if at == NOWHERE {
                continue;
            }
            let (place, in_heap) = unpack(at);
            match runs.last_mut() {
                Some(last)
                    if last.0 == place && last.1 + last.3 == tile && last.2 + last.3 == in_heap =>
                {
                    last.3 += 1;
                }
                _ => runs.push((place, tile, in_heap, 1)),
            }
        }
        if runs.is_empty() {
            return 0;
        }
        let mut mapped = 0u64;
        runs.sort_by_key(|r| r.0);
        let heaps: Vec<(usize, ID3D12Heap)> = {
            let pool = POOL.lock().unwrap_or_else(|e| e.into_inner());
            let mut places: Vec<usize> = runs.iter().map(|r| r.0).collect();
            places.dedup();
            places
                .into_iter()
                .filter_map(|p| {
                    pool.get(p)
                        .and_then(Option::as_ref)
                        .map(|h| (p, h.heap.clone()))
                })
                .collect()
        };
        for (place, heap) in &heaps {
            let mine: Vec<&(usize, u32, u32, u32)> =
                runs.iter().filter(|r| r.0 == *place).collect();
            let coordinates: Vec<D3D12_TILED_RESOURCE_COORDINATE> = mine
                .iter()
                .map(|r| D3D12_TILED_RESOURCE_COORDINATE {
                    X: r.1,
                    Y: 0,
                    Z: 0,
                    Subresource: 0,
                })
                .collect();
            let sizes: Vec<D3D12_TILE_REGION_SIZE> = mine
                .iter()
                .map(|r| D3D12_TILE_REGION_SIZE {
                    NumTiles: r.3,
                    ..Default::default()
                })
                .collect();
            let starts: Vec<u32> = mine.iter().map(|r| r.2).collect();
            let counts: Vec<u32> = mine.iter().map(|r| r.3).collect();
            let flags = vec![D3D12_TILE_RANGE_FLAG_NONE; mine.len()];
            let began = std::time::Instant::now();
            // SAFETY: live reserved buffer and pool heap; region/range counts match.
            unsafe {
                queue.UpdateTileMappings(
                    buffer,
                    coordinates.len() as u32,
                    Some(coordinates.as_ptr()),
                    Some(sizes.as_ptr()),
                    heap,
                    starts.len() as u32,
                    Some(flags.as_ptr()),
                    Some(starts.as_ptr()),
                    Some(counts.as_ptr()),
                    D3D12_TILE_MAPPING_FLAG_NONE,
                );
            }
            STATS[6].fetch_add(1, Ordering::Relaxed);
            STATS[7].fetch_add(began.elapsed().as_micros() as u64, Ordering::Relaxed);
            mapped += counts.iter().map(|&c| u64::from(c)).sum::<u64>();
            crate::host::tiles_mapped_on(queue);
        }
        mapped
    }
}

fn regions(
    tiles: &[u32],
) -> (
    Vec<D3D12_TILED_RESOURCE_COORDINATE>,
    Vec<D3D12_TILE_REGION_SIZE>,
) {
    let mut coordinates: Vec<D3D12_TILED_RESOURCE_COORDINATE> = Vec::new();
    let mut sizes: Vec<D3D12_TILE_REGION_SIZE> = Vec::new();
    for &tile in tiles {
        match (coordinates.last(), sizes.last_mut()) {
            (Some(c), Some(s)) if c.X + s.NumTiles == tile => s.NumTiles += 1,
            _ => {
                coordinates.push(D3D12_TILED_RESOURCE_COORDINATE {
                    X: tile,
                    Y: 0,
                    Z: 0,
                    Subresource: 0,
                });
                sizes.push(D3D12_TILE_REGION_SIZE {
                    NumTiles: 1,
                    ..Default::default()
                });
            }
        }
    }
    (coordinates, sizes)
}

impl Drop for Paged {
    fn drop(&mut self) {
        let state = self.state.get_mut().unwrap_or_else(|e| e.into_inner());
        let mut back = Vec::new();
        for (tile, &at) in state.at.iter().enumerate() {
            if at == NOWHERE {
                continue;
            }
            count_tile(self.class, bit(&state.card, tile as u32), false);
            let (place, first) = unpack(at);
            back.push((place, first, 1));
        }
        give_back(&back);
        STATS[0].fetch_sub(1, Ordering::Relaxed);
        STATS[1].fetch_sub(self.size, Ordering::Relaxed);
        BY_CLASS[self.class][0].fetch_sub(1, Ordering::Relaxed);
        BY_CLASS[self.class][1].fetch_sub(self.size, Ordering::Relaxed);
    }
}

/// Attaches `Arc<Paged>` to its `ID3D12Resource` via `SetPrivateDataInterface`
/// so tiles return to the pool only after D3D12 destroys the reserved buffer.
mod held {
    use super::Paged;
    use std::ffi::c_void;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};
    use windows::Win32::Graphics::Direct3D12::ID3D12Resource;
    use windows::core::{GUID, HRESULT, IUnknown, Interface};

    const KEY: GUID = GUID::from_u128(0x5d1c9b3e_70a4_4c62_9f1e_b8a2d4c6e013);

    #[repr(C)]
    struct Notice {
        methods: &'static [*const (); 3],
        references: AtomicU32,
        _paged: Arc<Paged>,
    }

    struct Methods([*const (); 3]);
    // SAFETY: static function pointers only.
    unsafe impl Sync for Methods {}
    static NOTICE: Methods = Methods([
        query as *const (),
        add_ref as *const (),
        release as *const (),
    ]);

    unsafe extern "system" fn query(
        this: *mut c_void,
        iid: *const GUID,
        out: *mut *mut c_void,
    ) -> HRESULT {
        // SAFETY: COM contract.
        unsafe {
            if out.is_null() {
                return HRESULT(0x8000_4003_u32 as i32);
            }
            if iid.as_ref().is_some_and(|iid| *iid == IUnknown::IID) {
                add_ref(this);
                *out = this;
                return HRESULT(0);
            }
            *out = std::ptr::null_mut();
        }
        HRESULT(0x8000_4002_u32 as i32)
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        // SAFETY: valid `Notice` allocation while refcount > 0.
        unsafe {
            (*this.cast::<Notice>())
                .references
                .fetch_add(1, Ordering::Relaxed)
                + 1
        }
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        // SAFETY: last release frees the `Box<Notice>`.
        unsafe {
            let left = (*this.cast::<Notice>())
                .references
                .fetch_sub(1, Ordering::AcqRel)
                - 1;
            if left == 0 {
                drop(Box::from_raw(this.cast::<Notice>()));
            }
            left
        }
    }

    pub(super) fn hang(buffer: &ID3D12Resource, paged: Arc<Paged>) {
        let notice = Box::into_raw(Box::new(Notice {
            methods: &NOTICE.0,
            references: AtomicU32::new(1),
            _paged: paged,
        }));
        // SAFETY: `IUnknown::from_raw` owns the initial ref and drops it after COM AddRefs.
        unsafe {
            let notice = IUnknown::from_raw(notice.cast());
            let _ = buffer.SetPrivateDataInterface(&KEY, &notice);
        }
    }
}

fn make_as(device: &ID3D12Device, size: u64, class: Class) -> Option<(ID3D12Resource, Arc<Paged>)> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: size.max(1),
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    let mut buffer: Option<ID3D12Resource> = None;
    // SAFETY: plain reserved-buffer creation on live device.
    if let Err(e) = unsafe {
        device.CreateReservedResource(
            &raw const desc,
            D3D12_RESOURCE_STATE_COMMON,
            None,
            &mut buffer,
        )
    } {
        tracing::warn!(error = %e, size, "page buffers: CreateReservedResource failed");
        return None;
    }
    let buffer = buffer?;
    let paged = Arc::new(Paged::new(size, class));
    STATS[8].fetch_add(1, Ordering::Relaxed);
    held::hang(&buffer, paged.clone());
    Some((buffer, paged))
}

static MADE: Mutex<Vec<(usize, Arc<Paged>)>> = Mutex::new(Vec::new());

/// Creates a two-sided paged reserved buffer for a refused title buffer copy.
pub(crate) fn make(size: u64, class: Class) -> Option<ID3D12Resource> {
    if !on() || size < floor() || class != Class::Refused {
        return None;
    }
    let host = crate::host::host()?;
    let Some(probe) = take(&host.device, 1, &card_room, false) else {
        STATS[9].fetch_add(1, Ordering::Relaxed);
        return None;
    };
    give_back(
        &probe
            .iter()
            .map(|r| (r.place, r.first, r.tiles))
            .collect::<Vec<_>>(),
    );
    let Some((buffer, paged)) = make_as(&host.device, size, class) else {
        STATS[9].fetch_add(1, Ordering::Relaxed);
        return None;
    };
    MADE.lock()
        .unwrap_or_else(|e| e.into_inner())
        .push((buffer.as_raw() as usize, paged));
    Some(buffer)
}

/// Mode 3: creates a direct-mapped reserved buffer for a window outside the card.
pub(crate) fn make_direct(size: u64) -> Option<ID3D12Resource> {
    if !three() || size < floor() {
        return None;
    }
    let host = crate::host::host()?;
    let Some(probe) = take_from(&host.device, 1, &|| false, false, Where::Direct) else {
        STATS[9].fetch_add(1, Ordering::Relaxed);
        return None;
    };
    give_back(
        &probe
            .iter()
            .map(|r| (r.place, r.first, r.tiles))
            .collect::<Vec<_>>(),
    );
    let Some((buffer, paged)) = make_as(&host.device, size, Class::Windows) else {
        STATS[9].fetch_add(1, Ordering::Relaxed);
        return None;
    };
    {
        let mut state = paged.state.lock().unwrap_or_else(|e| e.into_inner());
        state.cpu = vec![0; paged.tiles as usize];
    }
    paged.direct.store(true, Ordering::Release);
    MADE.lock()
        .unwrap_or_else(|e| e.into_inner())
        .push((buffer.as_raw() as usize, paged));
    Some(buffer)
}

/// Claims the `Arc<Paged>` created beside `buffer`.
pub(crate) fn claim(buffer: &ID3D12Resource) -> Option<Arc<Paged>> {
    if !on() {
        return None;
    }
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    let at = made
        .iter()
        .position(|(raw, _)| *raw == buffer.as_raw() as usize)?;
    Some(made.swap_remove(at).1)
}

/// Releases an unclaimed `make`/`make_direct` entry when buffer setup aborts.
pub(crate) fn unmade(buffer: &ID3D12Resource) {
    let _ = claim(buffer);
}

/// Periodic summary line for `host.rs` `Meter` when `DEKUBI_PAGE_BUFFERS` is on.
pub(crate) fn line() -> Option<String> {
    if !on() {
        return None;
    }
    let s: [u64; 26] = std::array::from_fn(|i| STATS[i].load(Ordering::Relaxed));
    let [windows, windows_whole, windows_card, windows_pc] = BY_CLASS[Class::Windows as usize]
        .each_ref()
        .map(|v| v.load(Ordering::Relaxed));
    let [refused, refused_whole, refused_card, refused_pc] = BY_CLASS[Class::Refused as usize]
        .each_ref()
        .map(|v| v.load(Ordering::Relaxed));
    let whole_pc = windows_whole + refused_whole;
    let saved = whole_pc as i64 - s[5] as i64;
    Some(format!(
        "pagebuf (Darner, mode={}): {} alive ({} made, {} fallback), whole {} MB; \
         windows={windows} ({} MB whole -> {} MB PC + {} MB card), refused={refused} ({} MB whole -> {} MB PC + {} MB card); \
         pool heaps {} MB card + {} MB PC (commit saved {} MB); \
         direct: tiles={} written={} MB mapped={} left_direct={}; UpdateTileMappings={} calls ({} us)",
        mode(),
        s[0],
        s[8],
        s[9],
        s[1] >> 20,
        windows_whole >> 20,
        windows_pc >> 20,
        windows_card >> 20,
        refused_whole >> 20,
        refused_pc >> 20,
        refused_card >> 20,
        s[4] >> 20,
        s[5] >> 20,
        saved / (1 << 20),
        s[20],
        s[21] >> 20,
        s[22],
        s[23],
        s[6],
        s[7],
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zeros_handles_aligned_and_unaligned_slices() {
        let mut buf = vec![0u8; 259];
        assert!(zeros(&buf));
        assert!(zeros(&buf[1..258]));
        buf[0] = 1;
        assert!(!zeros(&buf));
        buf[0] = 0;
        buf[131] = 0x80;
        assert!(!zeros(&buf[1..258]));
        buf[131] = 0;
        buf[258] = 1;
        assert!(zeros(&buf[..258]));
        assert!(!zeros(&buf));
    }

    #[test]
    fn admit_skips_zero_tiles_and_widens_nonzero_and_forced_tiles() {
        let paged = Paged::new(4 * TILE, Class::Refused);
        let mut cpu = vec![0u8; (4 * TILE) as usize];
        // Tile 0: all zeros -> skipped.
        // Tile 1: non-zero byte in middle -> widened to full tile 1 and added to plan.fresh.
        cpu[TILE as usize + 123] = 0x42;
        // Tile 2: all zeros, but declared GPU-written -> forced into plan.fresh.
        let forced_ranges = paged.declare(2 * TILE as usize + 16, 2 * TILE as usize + 32);
        assert_eq!(forced_ranges, vec![(2 * TILE as usize, 3 * TILE as usize)]);

        // SAFETY: `cpu` has length `4 * TILE`.
        let (kept, plan) = unsafe {
            paged.admit(
                &[
                    (0, 64),
                    (TILE as usize + 100, TILE as usize + 200),
                    (2 * TILE as usize, 3 * TILE as usize),
                ],
                cpu.as_ptr(),
            )
        };
        assert_eq!(plan.fresh, vec![1, 2]);
        assert_eq!(kept, vec![(TILE as usize, 3 * TILE as usize)]);

        // Second admit on already-mapped tile 1 keeps exact subrange and adds no fresh tiles.
        let (kept2, plan2) =
            unsafe { paged.admit(&[(TILE as usize + 100, TILE as usize + 200)], cpu.as_ptr()) };
        assert!(plan2.is_empty());
        assert_eq!(kept2, vec![(TILE as usize + 100, TILE as usize + 200)]);
    }

    #[test]
    fn heap_order_packs_fullest_heaps_first_when_enabled() {
        let fits = vec![(0, 500), (1, 0), (2, 100), (3, 100), (4, 900)];
        assert_eq!(heap_order(fits.clone(), false), vec![0, 1, 2, 3, 4]);
        assert_eq!(heap_order(fits, true), vec![2, 3, 0, 4]);
    }
}
