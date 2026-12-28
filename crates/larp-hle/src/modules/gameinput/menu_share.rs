//! `LARP_TRAINER=1` (off by default): a page shared with a mod menu running inside the title
//! (the Z-ROX trainer). We publish the host pads' buttons there, and while the menu says it is
//! open, the buttons that drive it (D-pad, A, B, LB, RB) are held back from the title, so they
//! move the menu and not the game. The menu writes a heartbeat; one that stops (the menu gone)
//! ends the hold within a second. Without the switch no page is mapped and nothing changes.
//!
//! Ported from Darner / Zettrox's `cgbj-controller-hold.patch` (Z-ROX), GPL-3.0.
use super::{A, B, DOWN, LEFT, LEFT_SHOULDER, RIGHT, RIGHT_SHOULDER, UP};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// "ZROX" in the address, 64 KiB aligned; the menu looks for the page here.
pub const ADDRESS: usize = 0x5A52_4F58_0000;
const MAGIC: u32 = 0x5A52_4F58;
const MENU_BUTTONS: u32 = UP | DOWN | LEFT | RIGHT | A | B | LEFT_SHOULDER | RIGHT_SHOULDER;

#[repr(C)]
struct Page {
    magic: AtomicU32,
    version: AtomicU32,
    buttons: AtomicU32,
    menu_open: AtomicU32,
    heartbeat: AtomicU32,
}

static PAGE: LazyLock<Option<&'static Page>> =
    LazyLock::new(|| if trainer() { map() } else { None });
static BEAT: Mutex<(u32, Option<Instant>)> = Mutex::new((0, None));

#[cfg(windows)]
fn map() -> Option<&'static Page> {
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc,
    };
    // SAFETY: a fresh committed page at a fixed address, or null if it is taken.
    let at = unsafe {
        VirtualAlloc(
            ADDRESS as *const _,
            4096,
            MEM_RESERVE | MEM_COMMIT,
            PAGE_READWRITE,
        )
    };
    if at as usize != ADDRESS {
        tracing::info!("trainer menu page not mapped (address taken)");
        return None;
    }
    // SAFETY: committed, zeroed, ours for the process' life; only atomics live there.
    let page = unsafe { &*(at as *const Page) };
    page.version.store(1, Ordering::Relaxed);
    page.magic.store(MAGIC, Ordering::Release);
    tracing::info!("trainer menu page mapped (LARP_TRAINER=1)");
    Some(page)
}

#[cfg(not(windows))]
fn map() -> Option<&'static Page> {
    None
}

/// Publishes the host pads' `buttons`; returns the buttons to hold back from the title.
pub fn exchange(buttons: u32) -> u32 {
    let Some(page) = *PAGE else { return 0 };
    exchange_at(page, buttons, &BEAT, Instant::now())
}

fn exchange_at(page: &Page, buttons: u32, state: &Mutex<(u32, Option<Instant>)>, now: Instant) -> u32 {
    page.buttons.store(buttons, Ordering::Release);
    if page.menu_open.load(Ordering::Acquire) != 1 {
        return 0;
    }
    let beat = page.heartbeat.load(Ordering::Acquire);
    let mut last = state.lock().unwrap_or_else(|e| e.into_inner());
    if last.0 != beat || last.1.is_none() {
        *last = (beat, Some(now));
    }
    if last
        .1
        .is_some_and(|t| now.duration_since(t) > Duration::from_secs(1))
    {
        return 0;
    }
    MENU_BUTTONS
}

pub(crate) fn trainer() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        trainer_said(std::env::var_os("LARP_TRAINER").as_deref())
            || trainer_said(std::env::var_os("DARNER_TRAINER").as_deref())
    })
}

/// Whether a value of `LARP_TRAINER` turns it on.
fn trainer_said(value: Option<&std::ffi::OsStr>) -> bool {
    value
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|v| v.trim() == "1")
}

#[cfg(test)]
#[test]
fn the_trainer_switch_ignores_surrounding_whitespace() {
    use std::ffi::OsStr;
    // cmd keeps the space in `set LARP_TRAINER=1 && larp ...`.
    for on in ["1", "1 ", " 1", "1\r\n"] {
        assert!(trainer_said(Some(OsStr::new(on))), "{on:?} turns it on");
    }
    for off in ["0", "", " ", "10", "on"] {
        assert!(
            !trainer_said(Some(OsStr::new(off))),
            "{off:?} leaves it off"
        );
    }
    assert!(!trainer_said(None));
}

#[test]
fn heartbeat_releases_stale_menu_and_only_holds_navigation() {
    let page = Page {
        magic: MAGIC.into(),
        version: 1.into(),
        buttons: 0.into(),
        menu_open: 0.into(),
        heartbeat: 1.into(),
    };
    let state = Mutex::new((0, None));
    let now = Instant::now();
    let sample = |t| exchange_at(&page, A | super::X, &state, t);
    assert_eq!(sample(now), 0);
    assert_eq!(page.buttons.load(Ordering::Acquire), A | super::X);
    page.menu_open.store(1, Ordering::Release);
    assert_eq!(sample(now) & (A | super::X), A);
    let later = now + Duration::from_millis(1001);
    assert_eq!(sample(later), 0);
    page.heartbeat.store(2, Ordering::Release);
    assert_eq!(sample(later), MENU_BUTTONS);
    page.menu_open.store(0, Ordering::Release);
    assert_eq!(sample(later), 0);
}
