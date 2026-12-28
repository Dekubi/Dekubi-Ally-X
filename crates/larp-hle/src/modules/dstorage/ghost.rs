//! `LARP_DSTORAGE_CACHE_TWO_HIT=1` (upstream: on for small caches): past 60%
//! of the store's budget, a decoded result over 64 KiB is written only the
//! second time it is asked for, so that blocks read once do not fill the
//! disk. From Larp More Better 0.9.0.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

const LARGE: usize = 64 << 10;
const FROM_PERCENT: u64 = 60;
const SLOTS: usize = 1 << 16;

/// Fingerprints of the keys refused once, two places for each.
struct Ghosts(Box<[AtomicU64]>);

impl Ghosts {
    fn new() -> Self {
        Self((0..SLOTS).map(|_| AtomicU64::new(0)).collect())
    }

    /// Whether `hash` was here before; it is from now on.
    fn seen(&self, hash: u64) -> bool {
        let tag = hash | 1;
        let first = (hash >> 48) as usize % SLOTS;
        let places = [&self.0[first], &self.0[first ^ 1]];
        for place in places {
            match place.compare_exchange(0, tag, Relaxed, Relaxed) {
                Ok(_) => return false,
                Err(there) if there == tag => return true,
                Err(_) => {}
            }
        }
        places[(hash >> 1 & 1) as usize].swap(tag, Relaxed) == tag
    }
}

fn filtered(len: usize, used: u64, cap: u64) -> bool {
    len > LARGE && u128::from(used) * 100 >= u128::from(cap) * u128::from(FROM_PERCENT)
}

/// Whether a result of `len` bytes may be written, with `used` of `cap` taken.
pub(super) fn admits(hash: impl FnOnce() -> u64, len: usize, used: u64, cap: u64) -> bool {
    static GHOSTS: OnceLock<Option<Ghosts>> = OnceLock::new();
    let ghosts = GHOSTS.get_or_init(|| {
        larp_gpu::startup::var("LARP_DSTORAGE_CACHE_TWO_HIT").is_ok_and(|v| v.trim() == "1").then(Ghosts::new)
    });
    ghosts.as_ref().is_none_or(|ghosts| !filtered(len, used, cap) || ghosts.seen(hash()))
}

#[test]
fn a_large_result_is_admitted_the_second_time_once_the_store_fills() {
    assert!(!filtered(LARGE, 99, 100));
    assert!(!filtered(LARGE + 1, 59, 100));
    assert!(filtered(LARGE + 1, 60, 100));
    let ghosts = Ghosts::new();
    let (a, b, c) = (0x1234_0000_0000_0010, 0x1234_0000_0000_0020, 0x1234_0000_0000_0040);
    assert!(!ghosts.seen(a) && ghosts.seen(a));
    assert!(!ghosts.seen(b) && ghosts.seen(b) && ghosts.seen(a));
    assert!(!ghosts.seen(c) && ghosts.seen(c), "a third key takes another's place");
}
