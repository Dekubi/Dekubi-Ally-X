//! `LARP_DSTORAGE_STATUS_WAIT=1` (upstream: on): the title's streaming
//! thread, which asks a pending status again and again, sleeps until one is
//! written, a millisecond at most. From Larp More Better 0.9.0, which also
//! lets the pager's drain sleep: not here, since that one can run on the
//! render thread and nothing marks it.

use std::cell::Cell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

use windows_sys::Win32::System::Threading::{WaitOnAddress, WakeByAddressAll};

/// Where the streaming thread's loop has its answer (build 1.0.2.1).
const POLLER: usize = 0x4fb_0c27;
const POLLS: u32 = 16;

static WRITTEN: AtomicU32 = AtomicU32::new(0);

pub(super) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| larp_gpu::startup::var("LARP_DSTORAGE_STATUS_WAIT").is_ok_and(|v| v.trim() == "1"))
}

/// A status was written.
pub(super) fn written() {
    if enabled() {
        WRITTEN.fetch_add(1, Ordering::Release);
        // SAFETY: an aligned atomic of the process's lifetime.
        unsafe { WakeByAddressAll(WRITTEN.as_ptr().cast()) };
    }
}

/// Pending answers in a row, and [`WRITTEN`] before the first of them.
#[derive(Clone, Copy, Default)]
struct Streak(u32, u32);

impl Streak {
    fn after(self, ready: bool, written: u32) -> (Self, Option<u32>) {
        if ready {
            return (Self::default(), None);
        }
        let Self(polls, before) = self;
        let before = if polls == 0 { written } else { before };
        if polls + 1 < POLLS { (Self(polls + 1, before), None) } else { (Self::default(), Some(before)) }
    }
}

/// `ask` for the title's code at `caller`, asked again after a sleep.
pub(super) fn poll(caller: usize, ask: impl Fn() -> bool) -> bool {
    if crate::runtime::main_image().and_then(|base| caller.checked_sub(base)) != Some(POLLER) {
        return ask();
    }
    thread_local! { static STREAK: Cell<Streak> = const { Cell::new(Streak(0, 0)) }; }
    let written = WRITTEN.load(Ordering::Acquire);
    let ready = ask();
    let (streak, sleep) = STREAK.get().after(ready, written);
    STREAK.set(streak);
    let Some(before) = sleep else { return ready };
    // SAFETY: both are aligned and alive for the call.
    unsafe { WaitOnAddress(WRITTEN.as_ptr().cast(), (&raw const before).cast(), 4, 1) };
    ask()
}

#[test]
fn the_sixteenth_pending_answer_sleeps_on_what_was_written_before_the_first() {
    let mut streak = Streak::default();
    let mut ask = |ready, written| {
        let (next, sleep) = streak.after(ready, written);
        streak = next;
        sleep
    };
    for written in 0..15 {
        assert_eq!(ask(false, 7 + written), None);
    }
    assert_eq!(ask(false, 40), Some(7), "one written meanwhile must not be slept through");
    assert_eq!(ask(false, 41), None);
    assert_eq!(ask(true, 41), None);
    for _ in 0..15 {
        assert_eq!(ask(false, 42), None);
    }
    assert_eq!(ask(false, 43), Some(42));
}
