//! The title's alias pool on the host: its textures' host copies share
//! memory where the title has them share physical pages (ported from
//! `CNF-Larp` `crates/larp-gpu/src/poolheap.rs` + `regions.rs`,
//! GPL-3.0-or-later).
//!
//! The title's render targets, depth buffers, and transient UAV textures lie
//! in one reservation, the alias pool (`xmem_aliaspool_reserve_va`), whose
//! virtual addresses map onto a small set of physical pages: resources whose
//! pass lifetimes do not overlap share the same physical pages.
//!
//! Here the pool's textures are placed in a shared `ID3D12Heap` via
//! `CreatePlacedResource`, and two of them overlap in the heap ONLY if the
//! title has them share at least one 64 KiB physical page. Every placed
//! texture also carries an `AliasFootprint` covering its `(heap_id, page_range)`
//! so `HostList`'s `ListAliasTracker` + `OwnerTable` emit D3D12
//! `D3D12_RESOURCE_BARRIER_TYPE_ALIASING` barriers whenever a write transfers
//! ownership of overlapping heap bytes between two placed textures.
//!
//! Sharing is enabled by default on cards whose DXGI local budget is under
//! 10 GiB (`crate::cardmem::share_pool()`, overridable via
//! `DEKUBI_ALIAS_SHARE=1/0`), and stays off when `DEKUBI_ALIAS_TARGETS=1`
//! (`crate::alias_rt`) is active.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock, RwLock};

#[cfg(windows)]
use windows::Win32::Graphics::Direct3D12::{
    D3D12_FEATURE_D3D12_OPTIONS, D3D12_FEATURE_DATA_D3D12_OPTIONS, D3D12_HEAP_DESC,
    D3D12_HEAP_FLAG_ALLOW_ONLY_NON_RT_DS_TEXTURES, D3D12_HEAP_FLAG_ALLOW_ONLY_RT_DS_TEXTURES,
    D3D12_HEAP_FLAG_NONE, D3D12_HEAP_FLAGS, D3D12_HEAP_PROPERTIES, D3D12_HEAP_TYPE_DEFAULT,
    D3D12_RESOURCE_DESC, D3D12_RESOURCE_DIMENSION_BUFFER, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL,
    D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_HEAP_TIER_2, ID3D12Heap,
    ID3D12Resource,
};

const PAGE: usize = 64 << 10;

/// How the title reserves its alias pool: `XMemVirtualAlloc(0, size,
/// MEM_RESERVE | 64 KiB pages, 0x23, 0x2404)` (`xmem_aliaspool_reserve_va`).
const POOL: (u32, u64, u32) = (0x2040_2000, 0x23, 0x2404);

/// High-bit tag for `poolheap` synthetic `AliasFootprint::section` IDs so they
/// can never collide with Win32 `HANDLE` values used by `alias_rt`.
const HEAP_ID_TAG: usize = 1usize << (usize::BITS - 1);
static NEXT_HEAP_ID: AtomicUsize = AtomicUsize::new(1);

fn next_heap_id() -> usize {
    HEAP_ID_TAG | NEXT_HEAP_ID.fetch_add(1, Relaxed)
}

/// Active alias-pool VA reservations: `start -> end`.
static POOL_RANGES: RwLock<BTreeMap<usize, usize>> = RwLock::new(BTreeMap::new());

/// How many times the title has reserved its alias pool (increments on initial
/// setup and on every frame reset / rebuild).
static POOL_PLACEMENTS: AtomicU64 = AtomicU64::new(0);

/// Callback provided by `ally-hle::modules::xmem` to query live 64 KiB physical
/// page mappings in `[from, to)` without blocking (`false` if lock is busy).
pub type MappedPages = fn(from: usize, to: usize, out: &mut Vec<(usize, [usize; 2])>) -> bool;

static MAPPED_PAGES: OnceLock<MappedPages> = OnceLock::new();

/// Registers `ally-hle`'s non-blocking physical-page query for alias-pool
/// layout construction.
pub fn mapped_pages_from(pages: MappedPages) {
    let _ = MAPPED_PAGES.set(pages);
}

/// Records an `XMemVirtualAlloc` reservation from `ally-hle`: adds it as the
/// active alias pool if `(kind, flags, protect) == POOL`, or carves it out of
/// any stale pool reservation if a non-pool allocation reused those addresses.
pub fn reserved(base: usize, len: usize, kind: u32, flags: u64, protect: u32, title_placed: bool) {
    if len == 0 {
        return;
    }
    crate::heapfeed::reserved(base, len, flags);
    if title_placed && (kind, flags, protect) != POOL {
        return;
    }
    let end = base.saturating_add(len);
    let mut ranges = POOL_RANGES.write().unwrap_or_else(|e| e.into_inner());
    if (kind, flags, protect) == POOL {
        POOL_PLACEMENTS.fetch_add(1, Relaxed);
        let held = ranges
            .range(..=base)
            .next_back()
            .is_some_and(|(_, &e)| end <= e);
        if !held {
            let gone: Vec<(usize, usize)> = ranges.iter().map(|(&b, &e)| (b, e)).collect();
            for (b, e) in gone {
                ranges.remove(&b);
                tracing::debug!(
                    base = format_args!("{b:#x}"),
                    len = format_args!("{:#x}", e - b),
                    "alias pool: earlier reservation retired for next pool"
                );
            }
            ranges.insert(base, end);
            tracing::info!(
                base = format_args!("{base:#x}"),
                len_mb = len >> 20,
                "alias pool: reservation tracked ({base:#x}+{len:#x})"
            );
        }
    } else {
        let cut: Vec<(usize, usize)> = ranges
            .iter()
            .filter(|&(&b, &e)| b < end && base < e)
            .map(|(&b, &e)| (b, e))
            .collect();
        for (b, e) in cut {
            ranges.remove(&b);
            if b < base {
                ranges.insert(b, base);
            }
            if end < e {
                ranges.insert(end, e);
            }
        }
    }
}

pub(crate) fn pool_ranges() -> Vec<(usize, usize)> {
    POOL_RANGES
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .map(|(&s, &e)| (s, e))
        .collect()
}

pub(crate) fn pool_placements() -> u64 {
    POOL_PLACEMENTS.load(Relaxed)
}

pub(crate) fn pool_range_of(address: usize) -> Option<(usize, usize)> {
    POOL_RANGES
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .range(..=address)
        .next_back()
        .filter(|&(_, &end)| address < end)
        .map(|(&start, &end)| (start, end))
}

#[cfg(windows)]
fn pool_pages(from: usize, to: usize) -> Option<Vec<(usize, [usize; 2])>> {
    let mut pages = Vec::new();
    MAPPED_PAGES.get()?(from, to, &mut pages).then_some(pages)
}

/// Live heap bytes currently held by active `poolheap` layouts.
static LIVE_HEAP_BYTES: AtomicU64 = AtomicU64::new(0);

/// Local VRAM bytes currently held by `poolheap` shared heaps.
pub(crate) fn allocated_bytes() -> u64 {
    LIVE_HEAP_BYTES.load(Relaxed)
}

// Counters since start:
const LAID_OUT: usize = 0;
const PLACED_TEXTURES: usize = 1;
const LATE: usize = 2;
const UNLIKE: usize = 3;
const BUSY: usize = 4;
const NO_HEAP: usize = 5;
const REFUSED: usize = 6;
const COUNTS: usize = 7;
static COUNT: [AtomicU64; COUNTS] = [const { AtomicU64::new(0) }; COUNTS];

/// Of the layout made last: members, bytes if each had its own heap, bytes in
/// the shared heaps.
static LAST: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

#[cfg(windows)]
mod win {
    use super::*;

    /// A title texture object at an address in the alias pool.
    struct Member {
        object: usize,
        end: usize,
        desc: D3D12_RESOURCE_DESC,
    }

    /// Where a member's host copy lies in the layout's heaps.
    struct Place {
        heap: usize,
        offset: u64,
        size: u64,
        desc: D3D12_RESOURCE_DESC,
    }

    /// A reservation's packed layout.
    struct Layout {
        range: (usize, usize),
        placement: u64,
        heaps: Vec<(ID3D12Heap, usize)>,
        held: u64,
        places: HashMap<usize, Place>,
    }

    impl Drop for Layout {
        fn drop(&mut self) {
            LIVE_HEAP_BYTES.fetch_sub(self.held, Relaxed);
            for &(_, heap_id) in &self.heaps {
                crate::alias_rt::section_gone(heap_id);
            }
        }
    }

    #[derive(Default)]
    struct State {
        members: BTreeMap<usize, Member>,
        layouts: Vec<Layout>,
        refused: Vec<(usize, usize, u64)>,
    }

    // SAFETY: D3D12 objects are free-threaded.
    unsafe impl Send for State {}

    static STATE: Mutex<Option<State>> = Mutex::new(None);

    fn state() -> std::sync::MutexGuard<'static, Option<State>> {
        STATE.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Registers a title texture `object` at `[address, end)` with host
    /// description `desc` if `address` lies inside an alias-pool reservation.
    pub(crate) fn member(object: usize, address: usize, end: usize, desc: D3D12_RESOURCE_DESC) {
        if desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER {
            return;
        }
        if pool_range_of(address).is_none() {
            return;
        }
        state()
            .get_or_insert_with(State::default)
            .members
            .insert(address, Member { object, end, desc });
    }

    /// Unregisters `object` at `address` when the title releases it.
    pub(crate) fn gone(object: usize, address: usize) {
        let mut g = state();
        let Some(s) = g.as_mut() else { return };
        if s.members.get(&address).is_some_and(|m| m.object == object) {
            s.members.remove(&address);
        }
    }

    /// Returns `(heap, offset, footprint)` for placing the host copy of the
    /// alias-pool texture at `address` with host description `desc`, or `None`
    /// if it should be created with memory of its own.
    pub(crate) fn texture(
        address: usize,
        desc: &D3D12_RESOURCE_DESC,
    ) -> Option<(ID3D12Heap, u64, crate::alias_rt::AliasFootprint)> {
        let found = place(address, desc);
        if found.is_some() {
            COUNT[PLACED_TEXTURES].fetch_add(1, Relaxed);
        }
        found
    }

    /// Counts a placement refused by `CreatePlacedResource` or `hold`.
    pub(crate) fn refused() {
        COUNT[REFUSED].fetch_add(1, Relaxed);
    }

    /// Attaches `heap` to `resource` via `SetPrivateDataInterface` so the heap
    /// stays alive until D3D12 destroys the placed resource.
    pub(crate) fn hold(resource: &ID3D12Resource, heap: &ID3D12Heap) -> bool {
        // {8E0B2F64-6C1D-4E57-9A33-51D0C7A4E2B9}
        const KEY: windows::core::GUID =
            windows::core::GUID::from_u128(0x8e0b2f64_6c1d_4e57_9a33_51d0c7a4e2b9);
        // SAFETY: plain COM call on live objects; D3D12 holds an AddRef on
        // `heap` until `resource` is destroyed.
        match unsafe { resource.SetPrivateDataInterface(&KEY, heap) } {
            Ok(()) => true,
            Err(e) => {
                static SAID: std::sync::Once = std::sync::Once::new();
                SAID.call_once(|| {
                    tracing::warn!(
                        error = %e,
                        "alias pool: placed texture could not hold its heap; falling back to committed (said once)"
                    );
                });
                false
            }
        }
    }

    fn same(a: &D3D12_RESOURCE_DESC, b: &D3D12_RESOURCE_DESC) -> bool {
        (
            a.Dimension,
            a.Width,
            a.Height,
            a.DepthOrArraySize,
            a.MipLevels,
            a.Format,
            a.SampleDesc.Count,
            a.SampleDesc.Quality,
            a.Flags,
        ) == (
            b.Dimension,
            b.Width,
            b.Height,
            b.DepthOrArraySize,
            b.MipLevels,
            b.Format,
            b.SampleDesc.Count,
            b.SampleDesc.Quality,
            b.Flags,
        )
    }

    fn place(
        address: usize,
        desc: &D3D12_RESOURCE_DESC,
    ) -> Option<(ID3D12Heap, u64, crate::alias_rt::AliasFootprint)> {
        if crate::alias_rt::on() {
            return None;
        }
        let range = pool_range_of(address)?;
        if !crate::cardmem::share_pool() {
            return None;
        }
        let placement = pool_placements();
        let mut g = state();
        let s = g.as_mut()?;
        if !s
            .layouts
            .iter()
            .any(|l| l.range == range && l.placement == placement)
        {
            let live = pool_ranges();
            s.layouts
                .retain(|l| l.placement == placement && live.contains(&l.range));
            s.refused
                .retain(|r| r.2 == placement && live.contains(&(r.0, r.1)));
            if s.refused.contains(&(range.0, range.1, placement)) {
                return None;
            }
            match lay_out(&s.members, range, placement) {
                Ok(layout) => s.layouts.push(layout),
                Err(Why::Busy) => {
                    COUNT[BUSY].fetch_add(1, Relaxed);
                    return None;
                }
                Err(Why::NoHeap) => {
                    COUNT[NO_HEAP].fetch_add(1, Relaxed);
                    s.refused.push((range.0, range.1, placement));
                    return None;
                }
            }
        }
        let layout = s
            .layouts
            .iter()
            .find(|l| l.range == range && l.placement == placement)?;
        let Some(place) = layout.places.get(&address) else {
            COUNT[LATE].fetch_add(1, Relaxed);
            return None;
        };
        if !same(&place.desc, desc) {
            COUNT[UNLIKE].fetch_add(1, Relaxed);
            return None;
        }
        let (ref heap, heap_id) = layout.heaps[place.heap];
        let start_page = (place.offset / PAGE as u64) as u32;
        let page_count = place.size.div_ceil(PAGE as u64).max(1) as u32;
        let footprint = crate::alias_rt::AliasFootprint {
            section: heap_id,
            ranges: vec![(start_page, page_count)],
        };
        Some((heap.clone(), place.offset, footprint))
    }

    enum Why {
        Busy,
        NoHeap,
    }

    /// Which heap a texture goes into on Heap Tier 1: RT/DS vs non-RT/DS.
    fn kind(desc: &D3D12_RESOURCE_DESC) -> usize {
        if (desc.Flags
            & (D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET | D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL))
            .0
            != 0
        {
            0
        } else {
            1
        }
    }

    fn lay_out(
        members: &BTreeMap<usize, Member>,
        range: (usize, usize),
        placement: u64,
    ) -> Result<Layout, Why> {
        let host = crate::host::host().ok_or(Why::NoHeap)?;
        let pages = pool_pages(range.0, range.1).ok_or(Why::Busy)?;
        let under = |from: usize, to: usize| {
            let first = pages.partition_point(|p| p.0 < (from & !(PAGE - 1)));
            pages[first..]
                .iter()
                .take_while(move |p| p.0 < to)
                .map(|p| p.1)
        };
        struct One {
            address: usize,
            desc: D3D12_RESOURCE_DESC,
            size: u64,
            alignment: u64,
            heap: usize,
        }
        let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS::default();
        // SAFETY: plain capability query into struct of matching size.
        let one_heap = unsafe {
            host.device.CheckFeatureSupport(
                D3D12_FEATURE_D3D12_OPTIONS,
                (&raw mut options).cast(),
                size_of::<D3D12_FEATURE_DATA_D3D12_OPTIONS>() as u32,
            )
        }
        .is_ok()
            && options.ResourceHeapTier.0 >= D3D12_RESOURCE_HEAP_TIER_2.0;
        let mut ones: Vec<One> = Vec::new();
        let mut by_page: HashMap<[usize; 2], Vec<usize>> = HashMap::new();
        for (&address, m) in members.range(range.0..range.1) {
            let mut any = false;
            for page in under(address, m.end) {
                by_page.entry(page).or_default().push(ones.len());
                any = true;
            }
            if !any {
                continue;
            }
            // SAFETY: plain query on a live device.
            let info = unsafe { host.device.GetResourceAllocationInfo(0, &[m.desc]) };
            if info.SizeInBytes == u64::MAX || info.Alignment == 0 {
                by_page
                    .values_mut()
                    .for_each(|v| v.retain(|&i| i != ones.len()));
                continue;
            }
            ones.push(One {
                address,
                desc: m.desc,
                size: info.SizeInBytes,
                alignment: info.Alignment.max(PAGE as u64),
                heap: if one_heap { 0 } else { kind(&m.desc) },
            });
        }
        if ones.is_empty() {
            return Err(Why::Busy);
        }
        let items: Vec<PackItem> = ones
            .iter()
            .map(|o| PackItem {
                address: o.address,
                size: o.size,
                alignment: o.alignment,
                heap: o.heap,
            })
            .collect();
        let heaps_n = if one_heap { 1 } else { 2 };
        let (offsets, heap_tops, heap_aligns) = pack_items(&items, &by_page, heaps_n);
        let flags: [D3D12_HEAP_FLAGS; 2] = if one_heap {
            [D3D12_HEAP_FLAG_NONE; 2]
        } else {
            [
                D3D12_HEAP_FLAG_ALLOW_ONLY_RT_DS_TEXTURES,
                D3D12_HEAP_FLAG_ALLOW_ONLY_NON_RT_DS_TEXTURES,
            ]
        };
        let mut heaps: Vec<(ID3D12Heap, usize)> = Vec::with_capacity(heaps_n);
        let mut held = 0u64;
        for n in 0..heaps_n {
            let top = heap_tops[n].max(PAGE as u64).next_multiple_of(PAGE as u64);
            let alignment = heap_aligns[n].max(PAGE as u64);
            let desc = D3D12_HEAP_DESC {
                SizeInBytes: top.next_multiple_of(alignment),
                Properties: D3D12_HEAP_PROPERTIES {
                    Type: D3D12_HEAP_TYPE_DEFAULT,
                    ..Default::default()
                },
                Alignment: alignment,
                Flags: flags[n],
            };
            let mut heap: Option<ID3D12Heap> = None;
            // SAFETY: plain heap creation on a live device.
            let made = unsafe { host.device.CreateHeap(&desc, &mut heap) };
            let Some(heap) = made.as_ref().ok().and(heap) else {
                tracing::warn!(
                    error = ?made.err(),
                    bytes = desc.SizeInBytes,
                    "alias pool: CreateHeap refused; textures will use committed memory"
                );
                return Err(Why::NoHeap);
            };
            crate::host::name(&heap, || {
                format!(
                    "alias pool {:#x}+{:#x} heap {n}",
                    range.0,
                    range.1 - range.0
                )
            });
            held += desc.SizeInBytes;
            heaps.push((heap, next_heap_id()));
        }
        LIVE_HEAP_BYTES.fetch_add(held, Relaxed);
        let own: u64 = ones.iter().map(|o| o.size).sum();
        COUNT[LAID_OUT].fetch_add(1, Relaxed);
        LAST[0].store(ones.len() as u64, Relaxed);
        LAST[1].store(own, Relaxed);
        LAST[2].store(held, Relaxed);
        tracing::info!(
            "poolheap (CNF-Larp): alias pool {:#x}+{:#x} laid out: {} of {} textures with pages, \
             {} MB separate -> {} MB in {} shared heap(s) (saved {} MB)",
            range.0,
            range.1 - range.0,
            ones.len(),
            members.range(range.0..range.1).count(),
            own >> 20,
            held >> 20,
            heaps.len(),
            own.saturating_sub(held) >> 20,
        );
        let places = ones
            .iter()
            .enumerate()
            .map(|(i, o)| {
                (
                    o.address,
                    Place {
                        heap: o.heap,
                        offset: offsets[i],
                        size: o.size,
                        desc: o.desc,
                    },
                )
            })
            .collect();
        Ok(Layout {
            range,
            placement,
            heaps,
            held,
            places,
        })
    }

    /// Periodic summary line for `host.rs` `Meter`, emitted once at least one
    /// layout has been created.
    pub(crate) fn line() -> Option<String> {
        let laid = COUNT[LAID_OUT].load(Relaxed);
        if laid == 0 {
            return None;
        }
        let members = state().as_ref().map_or(0, |s| s.members.len());
        let own = LAST[1].load(Relaxed);
        let held = LAST[2].load(Relaxed);
        Some(format!(
            "poolheap (CNF-Larp): on={} layouts={laid} members={members} last={} ({} MB separate -> {} MB heaps, saved {} MB); \
             placed={} late={} unlike={} refused={} busy={} no_heap={}",
            u8::from(crate::cardmem::share_pool()),
            LAST[0].load(Relaxed),
            own >> 20,
            held >> 20,
            own.saturating_sub(held) >> 20,
            COUNT[PLACED_TEXTURES].load(Relaxed),
            COUNT[LATE].load(Relaxed),
            COUNT[UNLIKE].load(Relaxed),
            COUNT[REFUSED].load(Relaxed),
            COUNT[BUSY].load(Relaxed),
            COUNT[NO_HEAP].load(Relaxed),
        ))
    }
}

#[cfg(windows)]
pub(crate) use win::{gone, hold, line, member, refused, texture};

/// Geometry of one item to pack into `poolheap`.
struct PackItem {
    address: usize,
    size: u64,
    alignment: u64,
    heap: usize,
}

/// Packs `items` largest-first into `heaps_n` heaps so two items overlap in a
/// heap ONLY if they share at least one physical page key in `by_page`.
/// Returns `(offsets, heap_tops, heap_alignments)`.
fn pack_items(
    items: &[PackItem],
    by_page: &HashMap<[usize; 2], Vec<usize>>,
    heaps_n: usize,
) -> (Vec<u64>, Vec<u64>, Vec<u64>) {
    let n = items.len();
    let mut shares: Vec<Vec<bool>> = vec![vec![false; n]; n];
    for there in by_page.values() {
        for &i in there {
            for &j in there {
                shares[i][j] = i != j;
            }
        }
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| (std::cmp::Reverse(items[i].size), items[i].address));
    let mut placed: Vec<Vec<(u64, u64, usize)>> = vec![Vec::new(); heaps_n];
    let mut ends: Vec<Vec<u64>> = vec![vec![0]; heaps_n];
    let mut offsets = vec![0u64; n];
    for &i in &order {
        let one = &items[i];
        let there = &mut placed[one.heap];
        let at = ends[one.heap]
            .iter()
            .map(|&end| end.next_multiple_of(one.alignment))
            .find(|&at| {
                there
                    .iter()
                    .all(|&(from, to, j)| to <= at || from >= at + one.size || shares[i][j])
            })
            .unwrap_or(0);
        offsets[i] = at;
        there.push((at, at + one.size, i));
        let end = at + one.size;
        let ends = &mut ends[one.heap];
        if let Err(spot) = ends.binary_search(&end) {
            ends.insert(spot, end);
        }
    }
    let tops = placed
        .iter()
        .map(|there| there.iter().map(|p| p.1).max().unwrap_or(0))
        .collect();
    let aligns = placed
        .iter()
        .map(|there| {
            there
                .iter()
                .map(|p| items[p.2].alignment)
                .max()
                .unwrap_or(PAGE as u64)
        })
        .collect();
    (offsets, tops, aligns)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_sharing_a_page_overlap_and_disjoint_items_do_not() {
        const MIB: u64 = 1 << 20;
        let items = vec![
            PackItem {
                address: 0x1000_0000,
                size: 4 * MIB,
                alignment: PAGE as u64,
                heap: 0,
            },
            PackItem {
                address: 0x1040_0000,
                size: 4 * MIB,
                alignment: PAGE as u64,
                heap: 0,
            },
            PackItem {
                address: 0x1080_0000,
                size: 2 * MIB,
                alignment: PAGE as u64,
                heap: 0,
            },
        ];
        // Items 0 and 1 share physical page [1, 0]; item 2 has its own page [1, 100].
        let mut by_page = HashMap::new();
        by_page.insert([1, 0], vec![0, 1]);
        by_page.insert([1, 100], vec![2]);

        let (offsets, tops, _) = pack_items(&items, &by_page, 1);
        assert_eq!(offsets[0], 0);
        assert_eq!(offsets[1], 0, "items sharing a page should overlap at 0");
        assert_eq!(
            offsets[2],
            4 * MIB,
            "disjoint item must not overlap items 0/1"
        );
        assert_eq!(tops[0], 6 * MIB);
    }

    #[test]
    fn non_transitive_sharing_prevents_illegal_overlap() {
        const MIB: u64 = 1 << 20;
        // A (4 MiB) shares with B (3 MiB), B shares with C (2 MiB), but A does NOT share with C.
        let items = vec![
            PackItem {
                address: 0x2000_0000,
                size: 4 * MIB,
                alignment: PAGE as u64,
                heap: 0,
            },
            PackItem {
                address: 0x2040_0000,
                size: 3 * MIB,
                alignment: PAGE as u64,
                heap: 0,
            },
            PackItem {
                address: 0x2080_0000,
                size: 2 * MIB,
                alignment: PAGE as u64,
                heap: 0,
            },
        ];
        let mut by_page = HashMap::new();
        by_page.insert([2, 0], vec![0, 1]);
        by_page.insert([2, 1], vec![1, 2]);

        let (offsets, tops, _) = pack_items(&items, &by_page, 1);
        assert_eq!(offsets[0], 0);
        assert_eq!(offsets[1], 0);
        assert_eq!(
            offsets[2],
            4 * MIB,
            "C does not share with A so it must sit after A"
        );
        assert_eq!(tops[0], 6 * MIB);
    }

    #[test]
    fn pool_reservation_replacement_and_carveout() {
        // Use a high private test address range so concurrent tests don't collide.
        let base1 = 0x7000_0000_0000usize;
        let len = 16 << 20;
        reserved(base1, len, POOL.0, POOL.1, POOL.2, false);
        assert_eq!(pool_range_of(base1 + 0x1000), Some((base1, base1 + len)));
        let p1 = pool_placements();

        // Reserving a new pool replaces the old one.
        let base2 = 0x7100_0000_0000usize;
        reserved(base2, len, POOL.0, POOL.1, POOL.2, false);
        assert_eq!(pool_range_of(base1 + 0x1000), None);
        assert_eq!(pool_range_of(base2 + 0x1000), Some((base2, base2 + len)));
        assert!(pool_placements() > p1);

        // Non-pool reservation overlapping the middle carves it out.
        reserved(base2 + (4 << 20), 4 << 20, 0x2000, 0, 4, false);
        assert_eq!(
            pool_range_of(base2 + 0x1000),
            Some((base2, base2 + (4 << 20)))
        );
        assert_eq!(pool_range_of(base2 + (5 << 20)), None);
        assert_eq!(
            pool_range_of(base2 + (9 << 20)),
            Some((base2 + (8 << 20), base2 + len))
        );
    }
}
