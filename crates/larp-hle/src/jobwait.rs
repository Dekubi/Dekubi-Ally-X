//! `LARP_JOB_FUTEX=1` (off here, on upstream): the title's job workers sleep on
//! their own awake word instead of a kernel event, and a wake claims exactly the
//! workers it needs. Ported from Larp More Better 0.9.0.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::*, fence};

use windows_sys::Win32::System::Threading::{WaitOnAddress, WakeByAddressSingle};

/// `Job_PoolWakeWorkers(pool, count)`.
const WAKE: usize = 0x04da_4240;
const WAKE_ENTRY: [u8; 16] =
    [0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x20, 0x8b, 0x71, 0x14, 0x48, 0x85, 0xf6];
/// The worker's `mov rcx, [rsi+0x18]; call WaitForSingleObject`, with its slot in `rsi`.
const WAIT: usize = 0x0221_c3b9;
const WAIT_BYTES: [u8; 9] = [0x48, 0x8b, 0x4e, 0x18, 0xe8, 0x0e, 0xc1, 0xf5, 0xfd];

const DEFAULT_SPINS: u32 = 16;
const MAX_SPINS: u32 = 4096;
/// A wake that is lost costs this much, as upstream.
const TIMEOUT_MS: u32 = 50;

static SPIN_ITERS: AtomicU32 = AtomicU32::new(DEFAULT_SPINS);

fn parse_spin_iters(raw: Option<&str>) -> u32 {
    raw.and_then(|v| v.trim().parse::<u32>().ok())
        .map_or(DEFAULT_SPINS, |n| n.min(MAX_SPINS))
}

// A pool: its slots, queues, highest priority and the pool it also takes from.
const POOL_QUEUES: usize = 0x08;
const POOL_WORKERS: usize = 0x14;
const POOL_TOP_PRIORITY: usize = 0x18;
const POOL_LINKED: usize = 0x30;
const SLOT_STRIDE: usize = 0x40;
const SLOT_POOL: usize = 0x08;
const SLOT_AWAKE: usize = 0x10;
const QUEUE_STRIDE: usize = 0x6008;
const QUEUE_DEQUEUE: usize = 0x04;
const QUEUE_SEQS: usize = 0x08;
const QUEUE_MASK: u32 = 0x7ff;

static READY: AtomicBool = AtomicBool::new(false);
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);

/// Whether a pushed job waits in `pool`.
///
/// # Safety
/// `pool` is 0 or a job pool of the title's.
unsafe fn has_job(pool: usize) -> bool {
    if pool == 0 {
        return false;
    }
    // SAFETY: the pool's fields; its queues live as long as it does.
    unsafe {
        let top = ((pool + POOL_TOP_PRIORITY) as *const i32).read_volatile();
        let queues = ((pool + POOL_QUEUES) as *const usize).read_volatile();
        top >= 0
            && queues != 0
            && (0..=top as usize).any(|level| {
                let queue = queues + level * QUEUE_STRIDE;
                let next = (*((queue + QUEUE_DEQUEUE) as *const AtomicU32)).load(Acquire);
                let seq = queue + QUEUE_SEQS + 4 * (next & QUEUE_MASK) as usize;
                (*(seq as *const AtomicU32)).load(Acquire) == next.wrapping_add(1)
            })
    }
}

/// Wakes sleepers until `ask` of the workers are awake.
fn claim<'a>(workers: usize, ask: i32, word: impl Fn(usize) -> &'a AtomicU32, mut wake: impl FnMut(&AtomicU32)) {
    fence(SeqCst);
    let mut need = i64::from(ask).min(workers as i64);
    need -= (0..workers).filter(|&i| word(i).load(SeqCst) != 0).count() as i64;
    for i in 0..workers {
        if need <= 0 {
            break;
        }
        if word(i).compare_exchange(0, 1, SeqCst, Relaxed).is_ok() {
            wake(word(i));
            need -= 1;
        }
    }
}

extern "system" fn wake_workers(pool: usize, count: i32) {
    if !READY.load(Acquire) || pool == 0 {
        // SAFETY: the function as it was, stored before this could be called.
        let original: extern "system" fn(usize, i32) = unsafe { std::mem::transmute(ORIGINAL.load(Acquire)) };
        return original(pool, count);
    }
    // SAFETY: the title passes one of its pools; the slots live as long as it does.
    let (workers, slots) = unsafe { (*((pool + POOL_WORKERS) as *const u32) as usize, *(pool as *const usize)) };
    if slots == 0 {
        return;
    }
    // SAFETY: as above, for each of the pool's `workers` slots.
    let word = |i: usize| unsafe { &*((slots + i * SLOT_STRIDE + SLOT_AWAKE) as *const AtomicU32) };
    // SAFETY: only the address is used.
    claim(workers, count, word, |word| unsafe { WakeByAddressSingle(word.as_ptr().cast()) });
}

extern "system" fn worker_wait(slot: usize) {
    // SAFETY: the calling worker's own slot.
    let awake = unsafe { &*((slot + SLOT_AWAKE) as *const AtomicU32) };
    let spins = SPIN_ITERS.load(Relaxed);
    for _ in 0..spins {
        if awake.load(Acquire) != 0 {
            return;
        }
        std::hint::spin_loop();
    }
    // Work pushed to the linked pool wakes no worker of this one.
    fence(SeqCst);
    // SAFETY: the slot's pool and the pool linked to it, or 0.
    let waiting = unsafe {
        let pool = ((slot + SLOT_POOL) as *const usize).read_volatile();
        pool != 0 && has_job((*((pool + POOL_LINKED) as *const AtomicUsize)).load(Acquire))
    };
    if waiting {
        awake.store(1, SeqCst);
        return;
    }
    let asleep = 0u32;
    // SAFETY: both are 4 aligned bytes that outlive the call.
    unsafe { WaitOnAddress(awake.as_ptr().cast(), (&raw const asleep).cast(), 4, TIMEOUT_MS) };
}

/// Places both hooks on the known retail build if `LARP_JOB_FUTEX=1` asks.
///
/// # Safety
/// `base` is the mapped title image and no title code runs yet.
pub unsafe fn install(blake3_hex: &str, base: usize) {
    if !larp_gpu::startup::var("LARP_JOB_FUTEX").is_ok_and(|v| v.trim() == "1")
        || !blake3_hex.eq_ignore_ascii_case(crate::joinwake::KNOWN_BLAKE3)
    {
        return;
    }
    // mov rcx, rsi; jmp [rip+0]; the address
    let mut stub = vec![0x48, 0x89, 0xf1, 0xff, 0x25, 0, 0, 0, 0];
    stub.extend((worker_wait as *const () as usize as u64).to_le_bytes());
    // SAFETY: both places are compared with the stock bytes; no title thread runs yet.
    let placed = unsafe {
        larp_loader::detour(base + WAKE, &WAKE_ENTRY, &[], wake_workers as *const () as usize, &ORIGINAL)
            .and_then(|()| larp_loader::call_stub(base + WAIT, &WAIT_BYTES, &stub))
    };
    let spins = parse_spin_iters(larp_gpu::startup::var("LARP_SYSDEP_SPIN_ITERS").ok().as_deref());
    SPIN_ITERS.store(spins, Relaxed);
    match placed {
        Ok(()) => {
            READY.store(true, Release);
            tracing::info!(spins, "job workers: address waits installed (LARP_JOB_FUTEX=1)");
        }
        Err(e) => tracing::warn!("job workers: address waits not placed, the title's events stay: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wake_claims_only_the_workers_still_missing() {
        let words = [0, 1, 0, 0].map(AtomicU32::new);
        let mut woken = 0;
        claim(4, 2, |i| &words[i], |_| woken += 1);
        assert_eq!(woken, 1);
        assert_eq!(words.each_ref().map(|w| w.load(Relaxed)), [1, 1, 0, 0]);
        claim(4, 9, |i| &words[i], |_| woken += 1);
        assert_eq!(woken, 3);
        claim(4, 9, |i| &words[i], |_| woken += 1);
        assert_eq!(woken, 3);
    }

    #[test]
    fn a_job_in_the_linked_pool_keeps_its_worker_awake() {
        let mut queue = vec![0u32; QUEUE_STRIDE / 4];
        let mut linked = [0usize; 8];
        linked[POOL_QUEUES / 8] = queue.as_mut_ptr() as usize;
        let mut pool = [0usize; 8];
        pool[POOL_LINKED / 8] = linked.as_ptr() as usize;
        let mut slot = [0usize; 8];
        slot[SLOT_POOL / 8] = pool.as_ptr() as usize;
        // SAFETY: laid out as the title's, one priority level.
        assert!(!unsafe { has_job(linked.as_ptr() as usize) } && !unsafe { has_job(0) });
        // SAFETY: inside `queue`, which nothing else uses.
        unsafe { (linked[POOL_QUEUES / 8] as *mut u32).add(QUEUE_SEQS / 4).write_volatile(1) };
        worker_wait(slot.as_ptr() as usize);
        // SAFETY: inside `slot`.
        assert_eq!(unsafe { ((slot.as_ptr() as usize + SLOT_AWAKE) as *const u32).read_volatile() }, 1);
    }
}
