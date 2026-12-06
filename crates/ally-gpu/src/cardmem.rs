//! Unified per-frame card memory budget and burst-allocation tracking
//! (ported from `CNF-Larp` `crates/larp-gpu/src/cardmem.rs`, GPL-3.0-or-later).
//!
//! The system's DXGI budget and usage are queried once per frame (or after
//! [`HELD`] during loading when frames do not advance), so title and
//! preparing threads avoid redundant `QueryVideoMemoryInfo` COM calls and
//! share one consistent view of card memory within a frame.
//!
//! Between DXGI queries, card-resident shadow/window allocations call
//! [`note_placed`] so bursts during loading cannot silently overshoot the
//! budget before DXGI's `CurrentUsage` reflects them.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// The card's memory as the layer goes by it, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Figures {
    /// Planned local VRAM budget (lower of system budget, small-card headroom,
    /// and any explicit cap).
    pub(crate) budget: u64,
    /// Local VRAM usage including in-frame burst allocations since the last
    /// DXGI query.
    pub(crate) used: u64,
    /// Non-local (shared) budget and usage.
    pub(crate) shared_budget: u64,
    pub(crate) shared_used: u64,
}

impl Figures {
    /// Target VRAM ceiling: the budget less a sixteenth of it, at least
    /// [`MARGIN_LEAST`] (256 MiB).
    pub(crate) fn target(&self) -> u64 {
        self.budget
            .saturating_sub((self.budget / 16).max(MARGIN_LEAST))
    }

    /// Raw `[budget, used, shared_budget, shared_used]` tuple expected by
    /// `Host::video_memory`.
    #[cfg(windows)]
    pub(crate) fn as_array(&self) -> [u64; 4] {
        [self.budget, self.used, self.shared_budget, self.shared_used]
    }
}

/// The least margin between the budget and the target (256 MiB).
const MARGIN_LEAST: u64 = 256 << 20;

/// Budget threshold under which alias-pool host textures share heaps
/// (`crate::poolheap`): cards with `< 10 GiB` local DXGI budget (e.g. 8 GB
/// cards, whose budget is ~6.6–7.2 GB) save ~700 MB VRAM; larger cards keep
/// dedicated copies unless `DEKUBI_ALIAS_SHARE=1` is set.
#[cfg(windows)]
const SHARE_UNDER: u64 = 10 << 30;

/// Whether alias-pool textures share host heaps (`crate::poolheap`):
/// `DEKUBI_ALIAS_SHARE=1` forces on, `0` forces off, default auto-enables
/// when the adapter's local DXGI budget is under [`SHARE_UNDER`] (10 GiB).
#[cfg(windows)]
pub(crate) fn share_pool() -> bool {
    static ASKED: std::sync::LazyLock<Option<bool>> = std::sync::LazyLock::new(|| {
        match std::env::var("DEKUBI_ALIAS_SHARE")
            .as_deref()
            .map(str::trim)
        {
            Ok("1") => Some(true),
            Ok("0") => Some(false),
            _ => None,
        }
    });
    static BY_BUDGET: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    ASKED.unwrap_or_else(|| match BY_BUDGET.get() {
        Some(&share) => share,
        None => crate::host::host()
            .and_then(|h| h.video_memory())
            .is_some_and(|[budget, ..]| *BY_BUDGET.get_or_init(|| budget < SHARE_UNDER)),
    })
}

/// How long cached DXGI figures are held when no frame begins (loading).
#[cfg(windows)]
const HELD: Duration = Duration::from_millis(50);

/// Whether per-frame DXGI figure caching is active (`DEKUBI_CARDMEM_CACHE=0`
/// queries DXGI on every call, as before).
#[cfg(windows)]
fn cache_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("DEKUBI_CARDMEM_CACHE").is_none_or(|v| v != "0"))
}

#[cfg(windows)]
struct Look {
    frame: u64,
    at: Option<Instant>,
    raw: Option<[u64; 4]>,
}

#[cfg(windows)]
static LOOK: Mutex<Look> = Mutex::new(Look {
    frame: 0,
    at: None,
    raw: None,
});

/// Bytes placed on the card by `shadow.rs` since the last DXGI query.
static PLACED_SINCE: AtomicU64 = AtomicU64::new(0);

// Counters reset on each periodic log line (`line`):
// 0: DXGI refreshes, 1: cache hits, 2: refreshes over target,
// 3: burst bytes tracked via `note_placed`.
const LOOKS: usize = 0;
const HITS: usize = 1;
const LOOKS_OVER: usize = 2;
const PLACED_BYTES: usize = 3;
static COUNT: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

/// Records `bytes` newly placed in local card memory since the last DXGI
/// query, so subsequent budget checks in the same frame see the burst.
#[cfg(windows)]
pub(crate) fn note_placed(bytes: u64) {
    PLACED_SINCE.fetch_add(bytes, Relaxed);
    COUNT[PLACED_BYTES].fetch_add(bytes, Relaxed);
}

/// Returns cached `[budget, used + placed_since, shared_budget, shared_used]`,
/// invoking `query` at most once per frame (or once per [`HELD`] when the
/// frame number has not advanced).
#[cfg(windows)]
pub(crate) fn cached_video_memory(query: impl FnOnce() -> Option<[u64; 4]>) -> Option<[u64; 4]> {
    if !cache_on() {
        return query();
    }
    let frame = crate::frame::current();
    let l = LOOK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if l.at
        .is_some_and(|at| l.frame == frame && at.elapsed() < HELD)
    {
        COUNT[HITS].fetch_add(1, Relaxed);
        return l.raw.map(with_placed);
    }
    drop(l);
    let raw = query();
    let mut l = LOOK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    l.raw = raw;
    l.frame = frame;
    l.at = Some(Instant::now());
    PLACED_SINCE.store(0, Relaxed);
    COUNT[LOOKS].fetch_add(1, Relaxed);
    if let Some([budget, used, shared_budget, shared_used]) = raw {
        let f = Figures {
            budget,
            used,
            shared_budget,
            shared_used,
        };
        if f.used > f.target() {
            COUNT[LOOKS_OVER].fetch_add(1, Relaxed);
        }
        return Some(f.as_array());
    }
    None
}

#[cfg(windows)]
fn with_placed([budget, used, shared_budget, shared_used]: [u64; 4]) -> [u64; 4] {
    [
        budget,
        used.saturating_add(PLACED_SINCE.load(Relaxed)),
        shared_budget,
        shared_used,
    ]
}

/// Periodic budget summary for `Meter` (every 5 s): target vs budget,
/// over/under MB, DXGI refreshes vs cache hits, refreshes over target, and
/// in-frame burst bytes tracked.
#[cfg(windows)]
pub(crate) fn line() -> Option<String> {
    if !cache_on() {
        return None;
    }
    let raw = LOOK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .raw?;
    let [budget, used, shared_budget, shared_used] = with_placed(raw);
    let f = Figures {
        budget,
        used,
        shared_budget,
        shared_used,
    };
    let looks = COUNT[LOOKS].swap(0, Relaxed);
    let hits = COUNT[HITS].swap(0, Relaxed);
    let over = COUNT[LOOKS_OVER].swap(0, Relaxed);
    let placed = COUNT[PLACED_BYTES].swap(0, Relaxed);
    let target = f.target();
    let (rel, diff) = if f.used > target {
        ("over", f.used - target)
    } else {
        ("under", target - f.used)
    };
    Some(format!(
        "cardmem (CNF-Larp): target {} MB of {} MB budget ({} MB in use, {rel} target by {} MB; shared {} / {} MB); \
         since last line: {looks} DXGI queries ({over} over target), {hits} cached hits, {} MB burst-tracked",
        target >> 20,
        f.budget >> 20,
        f.used >> 20,
        diff >> 20,
        f.shared_used >> 20,
        f.shared_budget >> 20,
        placed >> 20,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_leaves_at_least_256_mib_or_one_sixteenth() {
        const MIB: u64 = 1 << 20;
        const GIB: u64 = 1 << 30;
        // 4 GiB: 1/16 is 256 MiB -> 3840 MiB.
        let f4 = Figures {
            budget: 4 * GIB,
            used: 0,
            shared_budget: 0,
            shared_used: 0,
        };
        assert_eq!(f4.target(), 4 * GIB - 256 * MIB);
        // 8 GiB: 1/16 is 512 MiB -> 7680 MiB.
        let f8 = Figures {
            budget: 8 * GIB,
            used: 0,
            shared_budget: 0,
            shared_used: 0,
        };
        assert_eq!(f8.target(), 8 * GIB - 512 * MIB);
        // 2 GiB: 1/16 is 128 MiB < 256 MiB floor -> 1792 MiB.
        let f2 = Figures {
            budget: 2 * GIB,
            used: 0,
            shared_budget: 0,
            shared_used: 0,
        };
        assert_eq!(f2.target(), 2 * GIB - 256 * MIB);
    }
}
