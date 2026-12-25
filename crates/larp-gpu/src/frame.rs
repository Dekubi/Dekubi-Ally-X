//! Frame pacing: the title sets a frame interval and waits for each frame
//! to begin. Ours is a clock started by the first interval set, ticking
//! once per interval; the token is the frame number. Each event kind
//! (origin, vblank, flip) happens once per tick, so two waits for the same
//! kind never end on the same tick: the title polls the origin
//! with "token on time-out" (starting its next frame at once) and is paced
//! by a blocking wait for the flip before each present.
//!
//! shortcut: event offsets are ignored (every event is at the tick); tie
//! the clock to presentation if a title paces by them.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::object::{HRESULT, S_FALSE, S_OK, This};

mod framepace;
mod gate;
pub(crate) use gate::take_gate;

/// What a wait returns when its time is up first.
const TIMEOUT: HRESULT = S_FALSE;
/// The frame-origin event: the one that starts frames and makes tokens.
const ORIGIN: u32 = 0;
/// The flip event: the one the title waits for before each present.
const FLIP: u32 = 2;
/// Make the frame's token even if the wait times out (the title starts the
/// frame early).
const TOKEN_ON_TIMEOUT: u32 = 2;
const SIXTIETH: Duration = Duration::from_micros(16_667);

struct Clock {
    start: Instant,
    interval: Duration,
    /// The tick number at `start` (ticks go on across interval changes).
    first: u64,
}

static CLOCK: Mutex<Option<Clock>> = Mutex::new(None);
static FRAME: AtomicU64 = AtomicU64::new(0);
/// When the last frame began, for even pacing ([`even_pacing`]).
static LAST_BEGIN: Mutex<Option<Instant>> = Mutex::new(None);

/// Live override for even pacing from the F10 overlay: 0 = env default, 1 = off, 2 = on.
static EVEN_PACING_OVERRIDE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Sets or clears the live even-pacing override (called from the F10 settings overlay).
pub fn ask_even_pacing(on: Option<bool>) {
    let val = match on {
        None => 0,
        Some(false) => 1,
        Some(true) => 2,
    };
    EVEN_PACING_OVERRIDE.store(val, Ordering::Relaxed);
}

/// Status string for the F10 settings overlay.
pub fn even_pacing_status() -> String {
    if even_pacing() {
        "Active (live).".to_owned()
    } else {
        String::new()
    }
}

/// `LARP_EVEN_PACING=1`: frames begin at least one interval apart, never
/// sooner to catch up after a late frame (reduces judder with frame generation;
/// ported from larpcity/larp main / Zelbrad/VIda-LARP). Off unless set.
fn even_pacing() -> bool {
    match EVEN_PACING_OVERRIDE.load(Ordering::Relaxed) {
        1 => return false,
        2 => return true,
        _ => {}
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = asked_on("LARP_EVEN_PACING");
        if on {
            tracing::info!(
                "frame pacing: even (LARP_EVEN_PACING=1: frames begin at least one interval apart)"
            );
        }
        on
    })
}

/// Whether the switch `var`, off unless set, is turned on.
fn asked_on(var: &str) -> bool {
    std::env::var(var).ok().is_some_and(|v| {
        let s = v.trim();
        s == "1"
            || s.eq_ignore_ascii_case("on")
            || s.eq_ignore_ascii_case("true")
            || s.eq_ignore_ascii_case("yes")
    })
}

/// `LARP_FRAME_PACING=1` (VODKA 0.9.0, on by default there): the flip waits
/// of a title that runs below its cap are spaced evenly ([`framepace`]). Off
/// unless set: evening out the frames can cost a few percent of the rate.
fn frame_pacing() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = asked_on("LARP_FRAME_PACING");
        if on {
            tracing::info!("frame pacing: adaptive (LARP_FRAME_PACING=1)");
        }
        on
    })
}

/// Frame generation is asked for, so it paces the presents. Asked for and
/// not only running: at a start, in a menu or while it pauses a hold here
/// could keep it from generating.
fn generation_paces() -> bool {
    crate::dlssfg::asked_count() != 0
        || crate::dlssfg::generated_each() != 0
        || crate::xefg::on()
}

static PACER: Mutex<Option<framepace::Pacer>> = Mutex::new(None);

fn pacer() -> std::sync::MutexGuard<'static, Option<framepace::Pacer>> {
    PACER.lock().unwrap_or_else(|e| e.into_inner())
}

/// The frame the adaptive pacer last saw arrive goes now.
fn release_pacer() {
    if let Some(pacer) = pacer().as_mut() {
        pacer.released(Instant::now());
    }
}

fn clock() -> std::sync::MutexGuard<'static, Option<Clock>> {
    CLOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// The cap the player chose, in frames a second; 0: the title's own.
static CONFIGURED_FPS: AtomicU32 = AtomicU32::new(0);

/// Sets the cap the player chose (`None`: the title's own), for the title's
/// next request of an interval ([`capped`]).
pub fn configure_fps(fps: Option<u32>) {
    CONFIGURED_FPS.store(fps.unwrap_or(0), Ordering::Relaxed);
}

/// The interval for a request of `asked_us` microseconds under a cap of
/// `fps` (0: none). The title asks for 60 Hz at its start and on display
/// changes whatever the cap: that is the cap's interval (VODKA 0.7.1, by
/// @Anon0ne). A slower request (a 30 Hz cutscene) stays the title's.
fn capped(asked_us: u32, fps: u32) -> Duration {
    let asked = match asked_us {
        0 => SIXTIETH,
        us => Duration::from_micros(u64::from(us)),
    };
    if fps == 0 {
        return asked;
    }
    let cap = Duration::from_micros((1_000_000 + u64::from(fps) / 2) / u64::from(fps));
    match asked_us {
        16_666 | 16_667 => cap,
        _ => asked.max(cap),
    }
}

/// Device method: a frame every `length` microseconds. The period is how
/// many intervals a frame may take to reach the display (pipeline depth),
/// not part of the rate.
pub(crate) extern "system" fn set_interval(
    _: This,
    _output: This,
    length: u32,
    _period: u32,
    _flags: u32,
) -> HRESULT {
    let interval = capped(length, CONFIGURED_FPS.load(Ordering::Relaxed));
    tracing::info!(?interval, asked_us = length, "frame interval: asked by the title");
    // A new interval starts from now, after the last tick handed out.
    let first = LAST
        .iter()
        .map(|t| t.load(Ordering::Relaxed))
        .max()
        .unwrap_or(0);
    *clock() = Some(Clock {
        start: Instant::now(),
        interval,
        first,
    });
    S_OK
}

/// Device method: events are scheduled at every tick.
pub(crate) extern "system" fn schedule(
    _: This,
    _kind: u32,
    _offset: u32,
    _list: *const u8,
    _flags: u32,
) -> HRESULT {
    S_OK
}

/// Frames begun so far (frame waits that ended).
pub fn current() -> u64 {
    FRAME.load(Ordering::Relaxed)
}

/// Per event kind (origin, vblank, flip and later kinds): the last tick a
/// wait for it ended on.
static LAST: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

fn last(kind: u32) -> &'static AtomicU64 {
    &LAST[(kind as usize).min(LAST.len() - 1)]
}

/// The next tick after now and after the last one a wait for `kind` ended
/// on (an event happens once per tick: a wait woken a little early must not
/// let the next one end on the same tick), and how long until it.
fn next_tick(kind: u32) -> (u64, Duration, Duration) {
    let mut clock = clock();
    let c = clock.get_or_insert_with(|| Clock {
        start: Instant::now(),
        interval: SIXTIETH,
        first: 0,
    });
    let elapsed = c.start.elapsed().as_nanos();
    let interval = c.interval;
    let interval_ns = interval.as_nanos().max(1);
    let tick =
        (c.first + (elapsed / interval_ns + 1) as u64).max(last(kind).load(Ordering::Relaxed) + 1);
    let at = u128::from(tick - c.first) * interval_ns;
    (
        tick,
        Duration::from_nanos(at.saturating_sub(elapsed) as u64),
        interval,
    )
}

/// How long before a tick the thread wakes to watch the clock itself.
const SPIN_TAIL: Duration = Duration::from_micros(600);

/// `LARP_FRAME_WAITABLE_TIMER` (on unless `0`; VODKA 0.9.0): the last [`SPIN_TAIL`] of a frame's
/// wait is spun, so the frame begins on its tick and not when Windows next looks at its timers.
/// (VODKA keeps a high-resolution timer per thread; the standard library's sleep uses one too.)
fn sleep_precisely(wait: Duration) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let on = *ON.get_or_init(|| {
        std::env::var("LARP_FRAME_WAITABLE_TIMER").map_or(true, |v| v.trim() != "0")
    });
    if !on || wait.is_zero() {
        return std::thread::sleep(wait);
    }
    let end = Instant::now() + wait;
    // (A sleep of 0 gives the time slice away.)
    if wait > SPIN_TAIL {
        std::thread::sleep(wait - SPIN_TAIL);
    }
    while Instant::now() < end {
        std::hint::spin_loop();
    }
}

/// Device method: blocks until the next tick (or the time-out); an origin
/// wait then hands out the new frame's token. Other events keep the token
/// the title passes. Ticks are absolute (start plus whole intervals), so
/// lateness never accumulates.
pub(crate) extern "system" fn wait(
    _: This,
    kind: u32,
    timeout_ms: u32,
    _list: *const u8,
    flags: u32,
    token: *mut u64,
) -> HRESULT {
    larp_tracy::title_thread_name("title: waits for frame events");
    let _zones = crate::submitzones::enter(crate::submitzones::Place::FrameWait);
    let origin = kind == ORIGIN;
    let (mut tick, mut wait, interval) = next_tick(kind);
    let limit = Duration::from_millis(u64::from(timeout_ms));
    // A poll: its time is up before the clock's next tick can come.
    let _timed = crate::framewaits::call(if limit < interval {
        crate::framewaits::Call::EventPoll
    } else {
        crate::framewaits::Call::EventWait
    });
    // A blocking wait for an event that has happened since the last wait
    // for it ended (a frame took longer than a tick) ends at once, on the
    // tick that passed: sleeping on to the next one cost 17 ms of every
    // 730 ms frame (one run: "2.0 frame waits sleeping 16.8 ms"). Polls (a
    // time-out shorter than a tick) answer as before.
    let even = origin && even_pacing() && limit >= interval;
    if even {
        let begun = *LAST_BEGIN.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        wait = begun.map_or(Duration::ZERO, |b| {
            (b + interval).saturating_duration_since(now)
        });
    } else if limit >= wait && tick > last(kind).load(Ordering::Relaxed) + 1 {
        tick -= 1;
        wait = Duration::ZERO;
    }
    // One pacer at a time: the player's even pacing and frame generation go
    // before the adaptive one, which then forgets what it learned.
    let blocking_flip = kind == FLIP && limit >= interval && wait <= limit;
    let adaptive = blocking_flip && frame_pacing() && !even_pacing() && !generation_paces();
    if adaptive {
        let hold = pacer()
            .get_or_insert_default()
            .arrived(Instant::now(), interval.as_micros() as u32);
        wait = wait.max(hold.unwrap_or_default().min(limit));
    } else if blocking_flip && frame_pacing() {
        *pacer() = None;
    }
    // The end of the wait may be left to the present ([`gate`]). Not with
    // Frame Warp, which reads the look before the gate: it would grow old there.
    // Nor with Reflex, whose present markers are around the gate too.
    let mut at_flip = None;
    if blocking_flip && gate::enabled() {
        if generation_paces() || crate::latewarp::active() || crate::reflex::is_active() {
            gate::disarm();
        } else {
            at_flip = gate::arm(Instant::now(), interval, wait);
        }
    }
    crate::framewaits::slept(wait.min(limit).as_micros() as u64);
    let hr = if wait > limit {
        std::thread::sleep(limit);
        TIMEOUT
    } else {
        match at_flip {
            // Its lateness is the reserve's to cover: no spinning here.
            Some(first) if !first.is_zero() => std::thread::sleep(first),
            Some(_) => {}
            None => sleep_precisely(wait),
        }
        last(kind).fetch_max(tick, Ordering::Relaxed);
        if adaptive && at_flip.is_none() {
            release_pacer();
        }
        if even {
            let now = Instant::now();
            let mut begun = LAST_BEGIN.lock().unwrap_or_else(|e| e.into_inner());
            let target = begun.map_or(now, |b| b + interval);
            *begun = Some(
                if now.saturating_duration_since(target) < Duration::from_millis(2) {
                    target
                } else {
                    now
                },
            );
        }
        S_OK
    };
    #[cfg(feature = "diagnostics")]
    {
        use crate::copystat::{C, add};
        add(C::PaceWaits, 1);
        add(C::PaceUs, wait.min(limit).as_micros() as u64);
    }
    // A frame begun on a time-out takes no tick: its flip still does.
    if origin && (hr == S_OK || flags & TOKEN_ON_TIMEOUT != 0) {
        // Tokens count frames (consecutive), not ticks.
        let frame = FRAME.fetch_add(1, Ordering::Relaxed) + 1;
        // The title's frame as it begins one: the origin event's new token.
        larp_tracy::frame_mark_named!("title frame (origin event)");
        crate::host::tick();
        crate::stall::start();
        crate::cpusample::start();
        crate::reflex::submit_begin();
        if !token.is_null() {
            // SAFETY: checked non-null; the title passes its token.
            unsafe { token.write(frame) };
        }
    }
    #[cfg(feature = "diagnostics")]
    tracing::trace!(
        kind,
        timeout_ms,
        flags,
        hr,
        tick,
        wait_us = wait.as_micros() as u64,
        frame = current(),
        "frame wait: returned"
    );
    hr
}

/// Device method: no statistics are kept, so none are returned.
pub(crate) extern "system" fn statistics(
    _: This,
    _token: u64,
    _kinds: u32,
    count: *mut u32,
    _out: *mut u8,
) -> HRESULT {
    if !count.is_null() {
        // SAFETY: checked non-null.
        unsafe { count.write(0) };
    }
    S_OK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_60_hz_request_keeps_the_configured_cap() {
        for (asked, fps, us) in [
            (16_667, 40, 25_000),
            (16_666, 40, 25_000),
            (0, 40, 25_000),
            (25_000, 40, 25_000),
            (33_333, 40, 33_333),
            (16_667, 60, 16_667),
            (16_667, 120, 8_333),
            (16_666, 0, 16_666),
            (0, 0, 16_667),
        ] {
            assert_eq!(capped(asked, fps), Duration::from_micros(us), "{asked} at {fps}");
        }
    }
}
