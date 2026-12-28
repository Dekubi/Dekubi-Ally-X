//! `LARP_GPU_RECORD_POOL=1` (off here, on in Larp More Better 0.9.0, whose `poolfix.rs` this is from): room for twice
//! the title's 32-byte GPU records, for Series 1.0.2.1. In dense scenes all of them can be in use at once, and the
//! title then writes through the null record it gets. Its 48-byte records are `record_room.rs`'s.
//!
//! The records lie in a GPU slab (R4) that the title makes once at start, so the slab grows by 4 MiB first and the
//! record count only once that worked.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const VERIFIED: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
/// `gpu_slabs_init() -> bool` makes the slabs; `count(pool) -> u32` gives a pool's record count to all its users.
const SLABS_INIT: usize = 0x5C5_FF00;
const SLABS_ENTRY: [u8; 11] = [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40];
const COUNT: usize = 0x50C_EF10;
const COUNT_ENTRY: [u8; 7] = [0x48, 0x8B, 0x05, 0xD9, 0xFF, 0xAE, 0x05];
/// The slab's size in bytes (u64), read by `gpu_slabs_init` alone.
const SLAB_SIZE: usize = 0xA94_3920;
const POOL: u32 = 9;
const RECORD: u64 = 32;

const EXTRA: u64 = 4 << 20;
/// Of `EXTRA`, left for the slab's alignments.
const HEADROOM: u64 = 1 << 20;
/// The title's list of records given back in a frame has this many places and no check.
const MOST: u32 = 40_000;

static BASE: AtomicUsize = AtomicUsize::new(0);
static GROWN: AtomicBool = AtomicBool::new(false);
static SLABS_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static COUNT_ORIGINAL: AtomicUsize = AtomicUsize::new(0);

/// The count to give for the title's `stock`: twice it, within the bytes added and `MOST`, never less than it.
fn target(stock: u32) -> u32 {
    if stock == 0 {
        return 0;
    }
    let room = ((EXTRA - HEADROOM) / RECORD) as u32;
    stock.saturating_mul(2).min(stock.saturating_add(room)).min(MOST).max(stock)
}

extern "system" fn slabs_init() -> u64 {
    // SAFETY: stored by the detour before this can run, with this signature.
    let original: extern "system" fn() -> u64 = unsafe { std::mem::transmute(SLABS_ORIGINAL.load(Ordering::Acquire)) };
    let size = (BASE.load(Ordering::Acquire) + SLAB_SIZE) as *mut u64;
    // SAFETY: a global of the verified image, used by the function being called alone.
    let was = unsafe { size.read_unaligned() };
    if was == 0 {
        return original();
    }
    // SAFETY: as above.
    unsafe { size.write_unaligned(was.saturating_add(EXTRA)) };
    let made = original();
    // The title's bool is the low byte.
    if made as u8 != 0 {
        GROWN.store(true, Ordering::Release);
        return made;
    }
    // The title has freed what it had made by then: once more with its own size.
    // SAFETY: as above.
    unsafe { size.write_unaligned(was) };
    tracing::warn!("GPU records: the larger slab was refused; the title's size kept");
    original()
}

extern "system" fn count(pool: u32) -> u32 {
    // SAFETY: stored by the detour before this can run, with this signature.
    let original: extern "system" fn(u32) -> u32 = unsafe { std::mem::transmute(COUNT_ORIGINAL.load(Ordering::Acquire)) };
    let stock = original(pool);
    if pool != POOL || !GROWN.load(Ordering::Acquire) {
        return stock;
    }
    let now = target(stock);
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| tracing::info!("GPU records: room for {now}, the title's {stock}"));
    now
}

/// Call before the title runs.
pub fn install(hash: &str, base: usize) {
    if hash != VERIFIED || !larp_gpu::startup::var("LARP_GPU_RECORD_POOL").is_ok_and(|v| v.trim() == "1") {
        return;
    }
    BASE.store(base, Ordering::Release);
    // The count first: alone it changes nothing, as only the slab's detour sets `GROWN`.
    // SAFETY: whole first instructions of functions of this exact image, compared by the detour; the hooks have
    // their signatures; no title code runs yet.
    let placed = unsafe {
        larp_loader::detour(base + COUNT, &COUNT_ENTRY, &[3], count as *const () as usize, &COUNT_ORIGINAL).and_then(|()| {
            larp_loader::detour(base + SLABS_INIT, &SLABS_ENTRY, &[], slabs_init as *const () as usize, &SLABS_ORIGINAL)
        })
    };
    if let Err(e) = placed {
        tracing::warn!("GPU records: the title's count kept ({e})");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_count_grows_within_the_added_bytes_and_never_shrinks() {
        assert_eq!(target(0), 0);
        assert_eq!(target(20_000), 40_000);
        for stock in [1, 5_000, 20_000, 39_999, 40_000, 60_000, u32::MAX] {
            let now = target(stock);
            assert!(now >= stock);
            assert!(u64::from(now - stock) * RECORD <= EXTRA - HEADROOM);
            assert!(now <= MOST.max(stock));
        }
    }
}
