//! The title's graphics heap as one buffer in the card's memory, fed from
//! title memory at the moments the title states a range of it written
//! (`DEKUBI_HEAPFEED=1`, off by default).
//!
//! Title memory stays what the title reads and writes. The heap's title
//! buffer gets one buffer in the card's memory; its whole range goes up once
//! when it is made ([`fill`]). After that the title-side hooks (Stage 3) call
//! [`written`] with each range the title announces: the bytes are taken from
//! title memory into upload memory (`crate::staging`) at once, on the
//! caller's thread, and a copy of them into the card buffer is queued. Ahead
//! of every host submission the copies queued so far go to the copy lane
//! ([`send`], `Host::copy_send`), and the host queue waits for them
//! (`Host::behind_copies`). Nothing comes back from the card and nothing is
//! compared: the ranges the card alone writes (the title's frame heaps 4 and
//! 5, [`cards_own`]) are never a copy's destination.
//!
//! The feed's lock protects what the feed holds; upload memory is made with
//! no lock held, since every submission takes the lock, and the range it was
//! made for is worked out again under the lock before it is cut.
//!
//! Diagnostics builds, `DEKUBI_HEAP_CHECK=1`: the feed keeps a model of every
//! byte it queued and at each flip ([`flipped`]) compares title memory with
//! it over the heap but the transient pool ([`transient_pool`]). A
//! difference is a CPU write no announcement carried.
//!
//! Ported from larp-amd `crates/larp-gpu/src/heapfeed.rs` (GPL-3.0-or-later),
//! heapfeed Stage 2a: the core without larp's per-list read follow-up
//! (`Reads`/`Follow`, which need `askwhy`/`passrec`/`titleviews`). Stage
//! 2b: the title buffers of the heap share one copy over the card buffer
//! (`Shadow::fed`, [`keep`], [`holding`]); the heap's range is the title's
//! XMem reservations of flags `0x27` ([`reserved`], [`in_heap`]).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use crate::host::copylane::CopyUp;
use crate::staging::{Made, Piece, Staging, Want};

/// What the title's announcement was (for the counts only).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// A cache write-back of cached heap memory.
    WriteBack,
    /// The frame heaps' flip: what was allocated after the write-back job.
    Flip,
    /// A transient page released.
    TransientRelease,
    /// A kept transient page at a kick, up to its cursor.
    TransientKick,
    /// A transient page its context retired and still holds, at the enqueue
    /// of lists that read it.
    TransientRetired,
    /// The material constants pool.
    Material,
    /// The record pool.
    RecordPool,
    /// The instance lists a view's finish job fills (frame heap 5).
    InstanceLists,
    /// A write of the layer's own into title memory ([`layer_wrote`]).
    Layer,
}

/// How many [`Event`]s there are.
const EVENTS: usize = 9;

/// `DEKUBI_HEAPFEED=1`, and not with `DEKUBI_RECOMP=1`: the heap-event hooks
/// detour `0x4E4B670` (CLWB write-back) and `0x4DA8BD0` (material bind),
/// which `ally-recomp` replaces too (said once). Nor with renderer port 1
/// (`DEKUBI_PORT_CONSTANTS`, on by default off Ampere): it puts the same
/// heap in place.
pub fn asked() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let on = |name| std::env::var_os(name).is_some_and(|v| v == "1");
        if !on("DEKUBI_HEAPFEED") {
            return false;
        }
        if on("DEKUBI_RECOMP") {
            tracing::warn!(
                "DEKUBI_HEAPFEED=1 is ignored with DEKUBI_RECOMP=1: both replace the title's cache write-back and material bind"
            );
            return false;
        }
        if crate::port::on() {
            tracing::warn!(
                "DEKUBI_HEAPFEED=1 is ignored with renderer port 1 on (DEKUBI_PORT_CONSTANTS=0 turns it off): both claim the title's graphics heap"
            );
            return false;
        }
        true
    })
}

/// The XMem flags of the title's reservations that make up its graphics heap.
const GRAPHICS_HEAP: u64 = 0x27;

/// The graphics heap's reservations `[base, end)`, as made.
// shortcut: a released reservation is not taken out; the heap's live for the run.
static HEAP: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());

/// The title reserved `[base, base + len)` with XMem `flags` (every
/// reservation, from `poolheap::reserved`): kept if it is of the heap.
pub(crate) fn reserved(base: usize, len: usize, flags: u64) {
    if flags == GRAPHICS_HEAP && len != 0 && asked() {
        HEAP.lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((base, base.saturating_add(len)));
    }
}

/// Whether title memory `[at, end)` lies in the graphics heap: its
/// reservations, touching ones joined, cover it.
pub(crate) fn in_heap(at: u64, end: u64) -> bool {
    let heap = HEAP.lock().unwrap_or_else(|e| e.into_inner());
    !heap.is_empty() && covered(&joined(&heap), at as usize, end as usize)
}

/// Whether sorted, apart `runs` cover `[at, end)`.
fn covered(runs: &[(usize, usize)], at: usize, end: usize) -> bool {
    let i = runs.partition_point(|&(_, b)| b <= at);
    runs.get(i).is_some_and(|&(a, b)| a <= at && end <= b)
}

/// The heap's one copy over the card buffer (`Shadow::fed`), kept for the
/// run once made ([`keep`]).
static FED: OnceLock<Arc<crate::shadow::Shadow>> = OnceLock::new();

/// The heap's copy, made over the card buffer after [`fill`].
pub(crate) fn keep(copy: Arc<crate::shadow::Shadow>) {
    let _ = FED.set(copy);
}

/// The heap's copy, if title memory `[start, start + len)` lies in it.
pub(crate) fn holding(start: u64, len: u64) -> Option<Arc<crate::shadow::Shadow>> {
    copy_holding(start, len).cloned()
}

/// [`holding`] with no count taken.
pub(crate) fn copy_holding(start: u64, len: u64) -> Option<&'static Arc<crate::shadow::Shadow>> {
    holds(start, len).then(|| FED.get()).flatten()
}

/// A title buffer `[start, start + len)` of the heap outside the fed range
/// has a host copy of its own (said once).
pub(crate) fn beside(start: u64, len: u64) {
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| {
        tracing::warn!(
            "the title's graphics heap: a title buffer {start:#x}+{len:#x} outside the fed heap's range has a host copy of its own (said once)"
        )
    });
}

/// Whether the title-side hooks are all in ([`hooked`]).
static HOOKED: AtomicBool = AtomicBool::new(false);

/// Whether the heap is not fed: said once ([`refused`]).
static NOT_FED: AtomicBool = AtomicBool::new(false);

/// The title-side hooks are all in: announcements will come. Without this
/// the heap is not fed.
pub fn hooked() {
    HOOKED.store(true, Ordering::Relaxed);
}

/// Whether the heap is fed here (or is to be, once its title buffer is
/// asked for): otherwise a hook has nothing to tell.
pub fn on() -> bool {
    HOOKED.load(Ordering::Relaxed) && !NOT_FED.load(Ordering::Acquire) && asked()
}

/// A title buffer `[start, start + len)` of the graphics heap is asked for
/// a copy: whether the heap is fed. Says once why not.
pub(crate) fn feeding(start: u64, len: u64) -> bool {
    if NOT_FED.load(Ordering::Acquire) || !asked() {
        return false;
    }
    if made() {
        return true;
    }
    if !HOOKED.load(Ordering::Relaxed) {
        refused(
            start,
            len,
            "the heap events' hooks, the title's statements that a range of the heap is written, are not all in for this build",
        );
        return false;
    }
    true
}

/// The heap is not fed from now on, for `why` (said once).
pub(crate) fn refused(start: u64, len: u64, why: &str) {
    if !NOT_FED.swap(true, Ordering::AcqRel) {
        tracing::warn!(
            "the title's graphics heap {start:#x}+{len:#x} is not fed, its buffers have host copies of their own: {why}"
        );
    }
}

/// Whether the card buffer is made ([`fill`]).
pub(crate) fn made() -> bool {
    RANGE[1].load(Ordering::Acquire) != 0
}

/// A copy queued: `len` bytes from `offset` of upload buffer `buffer` (cut
/// from arena `arena`), to offset `at` of the card buffer.
pub(crate) struct Queued {
    pub(crate) buffer: ID3D12Resource,
    pub(crate) offset: u64,
    pub(crate) arena: Option<usize>,
    pub(crate) at: u64,
    pub(crate) len: u64,
}

/// The card buffer and the title memory `[start, end)` it is of.
struct Heap {
    start: usize,
    end: usize,
    buffer: ID3D12Resource,
}

/// What the feed holds, under one lock: an announcement takes its bytes and
/// queues its copy under it, so the copies are queued in the order the
/// bytes were taken, whatever threads announce.
struct Feed {
    heap: Option<Heap>,
    queued: Vec<Queued>,
    staging: Staging,
    /// The ranges the card alone writes, `[from, to)`, sorted and apart.
    cards_own: Vec<(usize, usize)>,
    /// With the check ([`check_on`]): the heap's bytes as the feed queued
    /// them, from the heap's start.
    #[cfg(feature = "diagnostics")]
    model: Option<Vec<u8>>,
}

// SAFETY: D3D12 resources are free-threaded; `Staging` is Send.
unsafe impl Send for Feed {}

static FEED: Mutex<Feed> = Mutex::new(Feed {
    heap: None,
    queued: Vec::new(),
    staging: Staging::new("upload memory of the fed graphics heap", uploads_made),
    cards_own: Vec::new(),
    #[cfg(feature = "diagnostics")]
    model: None,
});

/// The transient pool's title range `[from, to)` ([`transient_pool`]).
static TRANSIENT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// The title's transient pool is `[range.0, range.1)` of title memory: the
/// check leaves it out ([`flipped`]).
pub fn transient_pool(range: (usize, usize)) {
    TRANSIENT[0].store(range.0 as u64, Ordering::Relaxed);
    TRANSIENT[1].store(range.1 as u64, Ordering::Relaxed);
}

/// `DEKUBI_HEAP_CHECK=1` (diagnostics builds): the check of what went up
/// against title memory at each flip.
#[cfg(feature = "diagnostics")]
pub(crate) fn check_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("DEKUBI_HEAP_CHECK").is_some_and(|v| v == "1"))
}

fn feed() -> std::sync::MutexGuard<'static, Feed> {
    FEED.lock().unwrap_or_else(|e| e.into_inner())
}

/// The heap's title range `[start, end)` once its card buffer is made (0, 0
/// before): asked with no lock. Set once, under the feed's lock.
static RANGE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// Whether copies are queued (asked at every submission).
static QUEUED: AtomicBool = AtomicBool::new(false);

/// Since the last frame line: per [`Event`], copies queued and their bytes;
/// then ranges refused (in the card's own memory) and their bytes; ranges
/// dropped before the card buffer was made and their bytes; reads of title
/// memory that failed; microseconds the feed's lock was held.
static COUNTS: [AtomicU64; 2 * EVENTS + 6] = [const { AtomicU64::new(0) }; 2 * EVENTS + 6];
const REFUSED: usize = 2 * EVENTS;
const DROPPED: usize = 2 * EVENTS + 2;
const FAULTED: usize = 2 * EVENTS + 4;
const HELD_US: usize = 2 * EVENTS + 5;

fn count(at: usize, n: u64) {
    COUNTS[at].fetch_add(n, Ordering::Relaxed);
}

/// Upload buffers made for the feed since the start: arenas, buffers of
/// their own; and their bytes.
static MADE: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

fn uploads_made(arena: bool, bytes: u64) {
    let i = usize::from(!arena);
    MADE[i].fetch_add(1, Ordering::Relaxed);
    MADE[2 + i].fetch_add(bytes, Ordering::Relaxed);
}

/// Copies `len` bytes of title memory at `src` into `dst` (upload memory of
/// ours); a range that cannot be read is zeros (counted).
fn take(src: usize, dst: *mut u8, len: usize) {
    if crate::host::read(src as *const u8, dst, len) {
        return;
    }
    count(FAULTED, 1);
    // SAFETY: `dst` is mapped upload memory of `len` bytes, written only by
    // this thread under the feed's lock.
    unsafe { std::ptr::write_bytes(dst, 0, len) };
}

impl Feed {
    /// Title bytes `[from, to)` of the heap into upload memory, and their
    /// copy queued, in this one section of the feed's lock. `made`: upload
    /// memory made for this range's [`Want`] with the lock let go. `Err`: the
    /// range needs upload memory not yet made; nothing was taken or queued.
    fn queue(
        &mut self,
        start: usize,
        from: usize,
        to: usize,
        made: &mut Option<Made>,
    ) -> Result<(), Want> {
        let len = (to - from) as u64;
        let Piece {
            buffer,
            offset,
            data,
            arena,
        } = self.staging.cut_from(len, made)?;
        #[cfg(feature = "diagnostics")]
        if let Some(model) = &mut self.model {
            let beside = &mut model[from - start..to - start];
            take(from, beside.as_mut_ptr(), to - from);
            // SAFETY: `data` is mapped upload memory of `to - from` bytes,
            // apart from the model.
            unsafe { std::ptr::copy_nonoverlapping(beside.as_ptr(), data, to - from) };
            self.queued.push(Queued {
                buffer,
                offset,
                arena,
                at: (from - start) as u64,
                len,
            });
            QUEUED.store(true, Ordering::Release);
            return Ok(());
        }
        take(from, data, to - from);
        self.queued.push(Queued {
            buffer,
            offset,
            arena,
            at: (from - start) as u64,
            len,
        });
        QUEUED.store(true, Ordering::Release);
        Ok(())
    }
}

/// No upload memory could be made for a range of the heap (said once).
fn no_upload_memory() {
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| {
        tracing::warn!("the fed graphics heap: no upload memory; a range did not go up (said once)")
    });
}

/// The heap's title buffer `[start, start + len)`: its card buffer is made
/// and its whole range goes up from title memory, under the feed's lock (an
/// announcement is then either before it, and inside it, or after it, and
/// queued). False if the card buffer or upload memory could not be had (the
/// heap is then not fed), or if another fill came first.
pub(crate) fn fill(start: u64, len: u64) -> bool {
    let Some(buffer) = crate::host::host().and_then(|h| h.uav_buffer_now(len.next_multiple_of(1 << 16))) else {
        refused(start, len, "its card buffer could not be made");
        return false;
    };
    let (start, end) = (start as usize, (start + len) as usize);
    let mut made: Option<Made> = None;
    loop {
        let mut feed = feed();
        if feed.heap.is_some() {
            drop(feed);
            drop(made);
            return false;
        }
        #[cfg(feature = "diagnostics")]
        if check_on() {
            feed.model = Some(vec![0; end - start]);
        }
        if let Err(want) = feed.queue(start, start, end, &mut made) {
            #[cfg(feature = "diagnostics")]
            {
                feed.model = None;
            }
            drop(feed);
            drop(made.take());
            match want.make() {
                Some(m) => {
                    made = Some(m);
                    continue;
                }
                None => {
                    no_upload_memory();
                    refused(start as u64, len, "no upload memory for its first fill");
                    return false;
                }
            }
        }
        feed.heap = Some(Heap {
            start,
            end,
            buffer: buffer.clone(),
        });
        RANGE[0].store(start as u64, Ordering::Release);
        RANGE[1].store(end as u64, Ordering::Release);
        drop(feed);
        drop(made);
        tracing::info!(
            "the title's graphics heap {start:#x}+{len:#x}: one buffer in the card's memory, fed from title memory at the \
             title's announcements through the copy lane; nothing compared, nothing fetched back, no guards"
        );
        return true;
    }
}

/// Whether title memory `[at, at + len)` lies in the fed heap (two loads).
pub(crate) fn holds(at: u64, len: u64) -> bool {
    let end = RANGE[1].load(Ordering::Acquire);
    end != 0 && at >= RANGE[0].load(Ordering::Acquire) && at.saturating_add(len) <= end
}

/// The card buffer, with the title range it is of (start, bytes), once made.
pub(crate) fn card_buffer() -> Option<(ID3D12Resource, u64, u64)> {
    let feed = feed();
    let heap = feed.heap.as_ref()?;
    Some((
        heap.buffer.clone(),
        heap.start as u64,
        (heap.end - heap.start) as u64,
    ))
}

/// `[from, to)` without the ranges in `skip` (sorted and apart), in order.
fn outside(from: usize, to: usize, skip: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut at = from;
    for &(a, b) in skip.iter().filter(|&&(a, b)| a < to && b > from) {
        if a > at {
            out.push((at, a));
        }
        at = at.max(b);
    }
    if at < to {
        out.push((at, to));
    }
    out
}

/// These bytes of title memory, `[address, address + len)`, are final now
/// (`event`: what the announcement was). Cut to the heap's range: their copy
/// into the card buffer is queued, with the bytes as they are now, ahead of
/// the next host submission; what lies in the card's own ranges is refused
/// (counted). Before the card buffer is made they are dropped (counted): its
/// first fill carries them. Called from any title thread.
pub fn written(address: usize, len: usize, event: Event) {
    if len == 0 || !on() {
        return;
    }
    let end = address.saturating_add(len);
    let (start, stop) = (
        RANGE[0].load(Ordering::Acquire) as usize,
        RANGE[1].load(Ordering::Acquire) as usize,
    );
    if stop != 0 && (address >= stop || end <= start) {
        return;
    }
    let mut at = address;
    let mut made: Option<Made> = None;
    let mut refused = false;
    loop {
        let mut feed = feed();
        let held = std::time::Instant::now();
        let Some(heap) = &feed.heap else {
            drop(feed);
            drop(made);
            count(DROPPED, 1);
            count(DROPPED + 1, len as u64);
            return;
        };
        let (start, from, to) = (heap.start, at.max(heap.start), end.min(heap.end));
        let mut wanted: Option<(Want, usize)> = None;
        if from < to {
            let pieces = outside(from, to, &feed.cards_own);
            let mut kept = 0;
            for (a, b) in pieces {
                match feed.queue(start, a, b, &mut made) {
                    Ok(()) => {
                        kept += b - a;
                        count(2 * event as usize, 1);
                        count(2 * event as usize + 1, (b - a) as u64);
                    }
                    Err(want) => {
                        wanted = Some((want, a));
                        break;
                    }
                }
            }
            // The card's own bytes passed over in this section.
            let passed = wanted.as_ref().map_or(to, |w| w.1) - from;
            if kept < passed {
                if !refused {
                    count(REFUSED, 1);
                    refused = true;
                }
                count(REFUSED + 1, (passed - kept) as u64);
            }
        }
        drop(feed);
        count(HELD_US, held.elapsed().as_micros() as u64);
        drop(made.take());
        let Some((want, a)) = wanted else { return };
        match want.make() {
            Some(m) => made = Some(m),
            None => {
                no_upload_memory();
                return;
            }
        }
        at = a;
    }
}

/// The layer itself wrote title memory `[at, at + len)` on the CPU: what of
/// it lies in the fed heap goes up as an announcement does.
pub(crate) fn layer_wrote(at: usize, len: usize) {
    let (start, end) = (
        RANGE[0].load(Ordering::Acquire) as usize,
        RANGE[1].load(Ordering::Acquire) as usize,
    );
    if end != 0 && at < end && at.saturating_add(len) > start {
        written(at, len, Event::Layer);
    }
}

/// The ranges the card alone writes (the title's frame heaps 4 and 5) are
/// now `ranges`: what an announcement holds there is refused. The hooks tell
/// it at each frame flip.
pub fn cards_own(ranges: &[(usize, usize)]) {
    let joined = joined(ranges);
    feed().cards_own = joined;
}

/// `ranges` without empty ones, sorted, overlapping or touching ones joined.
fn joined(ranges: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut own: Vec<(usize, usize)> = ranges.iter().copied().filter(|&(a, b)| a < b).collect();
    own.sort_unstable();
    let mut joined: Vec<(usize, usize)> = Vec::with_capacity(own.len());
    for (a, b) in own {
        match joined.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => joined.push((a, b)),
        }
    }
    joined
}

/// The title's frame heaps flipped (after the flip's own [`written`] calls):
/// with the check, title memory is compared with what went up.
pub fn flipped() {
    #[cfg(feature = "diagnostics")]
    if check_on() && on() {
        check();
    }
}

/// At a flip, with the check: title memory over the heap's range but the
/// transient pool against the model, under the feed's lock. One line when
/// something differs: the bytes, the 4 KiB pages they lie in, those in the
/// card's own ranges, and the first sixteen differing bytes.
#[cfg(feature = "diagnostics")]
fn check() {
    const CHUNK: usize = 1 << 20;
    let feed = feed();
    let (Some(heap), Some(model)) = (&feed.heap, &feed.model) else {
        return;
    };
    let transient = (
        TRANSIENT[0].load(Ordering::Relaxed) as usize,
        TRANSIENT[1].load(Ordering::Relaxed) as usize,
    );
    // Not before the transient pool is known: its pages would be compared.
    if transient.0 >= transient.1 {
        return;
    }
    let own = |at: usize| {
        let i = feed.cards_own.partition_point(|&(_, b)| b <= at);
        feed.cards_own.get(i).is_some_and(|&(a, _)| a <= at)
    };
    let mut now = vec![0u8; CHUNK];
    let (mut bytes, mut pages, mut in_own, mut unread) = (0u64, 0u64, 0u64, 0u64);
    let mut last_page = usize::MAX;
    let mut first: Vec<(usize, u8, u8)> = Vec::new();
    for (a, b) in outside(heap.start, heap.end, &[transient]) {
        let mut at = a;
        while at < b {
            let n = (b - at).min(CHUNK);
            let now = &mut now[..n];
            if !crate::host::read(at as *const u8, now.as_mut_ptr(), n) {
                unread += n as u64;
                at += n;
                continue;
            }
            let was = &model[at - heap.start..at - heap.start + n];
            if now != was {
                for (i, (&is, &went)) in
                    now.iter().zip(was).enumerate().filter(|(_, (x, y))| x != y)
                {
                    let address = at + i;
                    bytes += 1;
                    if address >> 12 != last_page {
                        last_page = address >> 12;
                        pages += 1;
                    }
                    in_own += u64::from(own(address));
                    if first.len() < 16 {
                        first.push((address, went, is));
                    }
                }
            }
            at += n;
        }
    }
    drop(feed);
    if bytes > 0 || unread > 0 {
        let first: Vec<String> = first
            .iter()
            .map(|(a, went, is)| format!("{a:#x} {went:02x}>{is:02x}"))
            .collect();
        tracing::warn!(
            "the fed graphics heap at the flip (DEKUBI_HEAP_CHECK=1): {bytes} bytes of title memory differ from what went up, \
             in {pages} pages of 4 KiB, {in_own} of them in the card's own ranges; the first (address, went up > now) {}; \
             {unread} bytes could not be read",
            first.join(", ")
        );
    }
}

/// The frame line: copies queued per announcement kind, refused, dropped.
pub(crate) fn line(frames: f64) {
    let c: [u64; 2 * EVENTS + 6] = std::array::from_fn(|i| COUNTS[i].swap(0, Ordering::Relaxed));
    if !made() {
        return;
    }
    let n = |v: u64| v as f64 / frames;
    let mb = |v: u64| v as f64 / 1e6 / frames;
    let queued: u64 = (0..EVENTS).map(|e| c[2 * e]).sum();
    let bytes: u64 = (0..EVENTS).map(|e| c[2 * e + 1]).sum();
    tracing::info!(
        "the fed graphics heap per frame: {:.1} copies ({:.2} MB); refused in the card's own memory {:.2} ({:.3} MB), \
         dropped before the card buffer {:.2} ({:.3} MB); lock held {:.0} us; failed title reads {:.2}; upload arenas made {}",
        n(queued),
        mb(bytes),
        n(c[REFUSED]),
        mb(c[REFUSED + 1]),
        n(c[DROPPED]),
        mb(c[DROPPED + 1]),
        n(c[HELD_US]),
        n(c[FAULTED]),
        MADE[0].load(Ordering::Relaxed),
    );
}

/// Whether copies wait for a submission ([`send`]).
pub(crate) fn queued() -> bool {
    QUEUED.load(Ordering::Acquire)
}

/// Ahead of host submission `number`'s lists: every copy queued so far goes
/// to the copy lane (`Host::copy_send`), in the order queued, the staging
/// pieces taken by `number`. The caller then puts the host queue behind them
/// (`Host::behind_copies`) before `number` signals its fence: staging and the
/// lane reuse their memory and lists once `submissions().1 >= number`.
pub(crate) fn send(host: &crate::host::Host, number: u64) {
    let (queued, buffer) = {
        let mut feed = feed();
        QUEUED.store(false, Ordering::Release);
        let queued = std::mem::take(&mut feed.queued);
        for q in &queued {
            feed.staging.taken(q.arena, number);
        }
        let Some(heap) = &feed.heap else { return };
        (queued, heap.buffer.clone())
    };
    if queued.is_empty() {
        return;
    }
    let copies: Vec<CopyUp> = queued
        .iter()
        .map(|q| CopyUp {
            to: buffer.clone(),
            from: q.buffer.clone(),
            offset: q.offset,
            at: q.at,
            len: q.len,
        })
        .collect();
    host.copy_send(number, &copies);
    // A buffer of its own is kept until this submission has finished; an
    // arena's piece by its arena.
    for q in queued {
        if q.arena.is_none() {
            crate::host::retire(q.buffer);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{covered, joined, outside};

    #[test]
    fn in_heap_joins_touching_reservations() {
        let runs = joined(&[(0x3000, 0x4000), (0x1000, 0x2000), (0x2000, 0x3000), (0x6000, 0x7000)]);
        assert!(covered(&runs, 0x1800, 0x3800));
        assert!(covered(&runs, 0x1000, 0x4000));
        assert!(!covered(&runs, 0x3800, 0x6800));
        assert!(!covered(&runs, 0x800, 0x1800));
        assert!(!covered(&[], 0x1000, 0x1001));
    }

    #[test]
    fn fed_copy_is_one_for_two_buffers_inside_it() {
        let copy = crate::shadow::Shadow::unbacked(0x10_0000, std::ptr::null_mut(), 0x1_0000, false);
        super::keep(copy.clone());
        super::RANGE[0].store(0x10_0000, super::Ordering::Release);
        super::RANGE[1].store(0x11_0000, super::Ordering::Release);
        let a = super::holding(0x10_0000, 0x100).expect("inside");
        let b = super::holding(0x10_8000, 0x8000).expect("inside");
        assert!(std::sync::Arc::ptr_eq(&a, &b) && std::sync::Arc::ptr_eq(&a, &copy));
        assert!(super::holding(0x10_ff00, 0x200).is_none());
        super::RANGE[1].store(0, super::Ordering::Release);
        super::RANGE[0].store(0, super::Ordering::Release);
    }

    #[test]
    fn outside_skips_the_cards_own_ranges() {
        assert_eq!(outside(0, 100, &[]), vec![(0, 100)]);
        assert_eq!(
            outside(0, 100, &[(10, 20), (50, 60)]),
            vec![(0, 10), (20, 50), (60, 100)]
        );
        assert_eq!(outside(15, 55, &[(10, 20), (50, 60)]), vec![(20, 50)]);
        assert!(outside(10, 20, &[(0, 30)]).is_empty());
    }

    #[test]
    fn cards_own_ranges_are_sorted_and_joined() {
        assert_eq!(
            joined(&[(50, 60), (5, 5), (10, 20), (20, 30), (55, 70)]),
            vec![(10, 30), (50, 70)]
        );
    }
}
