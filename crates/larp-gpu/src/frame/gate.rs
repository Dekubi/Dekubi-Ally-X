//! The present gate (`LARP_PRESENT_GATE`, on unless `0`), after VODKA 0.9.2
//! (GPL-3.0-or-later): the flip wait ends a little before its deadline and
//! the rest is waited right before the swap chain's Present, so the time the
//! picture's copy takes no longer moves the present. The deadline is the
//! flip's own: a frame that comes later waits for nothing.

use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

/// After a gap this long the time learned is forgotten.
const GAP: Duration = Duration::from_millis(250);
const MIN: Duration = Duration::from_millis(1);
const MAX: Duration = Duration::from_millis(6);
/// Added to the time from flip to gate seen lately.
const MARGIN: Duration = Duration::from_micros(300);
const INITIAL: Duration = Duration::from_millis(4);
/// Below this interval (over 250 frames a second) the wait is not split.
const SHORTEST: Duration = Duration::from_millis(4);

pub(super) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    crate::perf_flags::env_bool(&ON, "LARP_PRESENT_GATE", "pace presents at the swap chain")
}

/// The rest of one flip's wait, for the present after it.
pub(crate) struct Gate {
    /// When the flip's wait was to end.
    released: Instant,
    deadline: Instant,
}

struct State {
    pending: Option<Gate>,
    /// The longest time from flip to gate seen lately.
    peak: Duration,
    last: Option<Instant>,
}

static STATE: Mutex<State> = Mutex::new(State {
    pending: None,
    peak: INITIAL,
    last: None,
});

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

impl State {
    fn arm(&mut self, now: Instant, interval: Duration, wait: Duration) -> Option<Duration> {
        self.pending = None;
        if interval < SHORTEST {
            return None;
        }
        if self.last.is_none_or(|last| now.saturating_duration_since(last) > GAP) {
            self.peak = INITIAL;
        }
        let reserve = (self.peak + MARGIN).clamp(MIN, MAX.min(interval * 55 / 100));
        let first = wait.saturating_sub(reserve);
        self.pending = Some(Gate {
            released: now + first,
            deadline: now + wait,
        });
        Some(first)
    }

    /// Follows a longer time at once and a shorter one slowly; one stall
    /// counts for no more than the longest reserve.
    fn observe(&mut self, work: Duration, at: Instant) {
        self.peak = work.max(self.peak - self.peak / 500).min(MAX - MARGIN);
        self.last = Some(at);
    }
}

/// Splits a flip's `wait`: how much of it to wait at the flip. `None`: all
/// of it, there is no gate.
pub(super) fn arm(now: Instant, interval: Duration, wait: Duration) -> Option<Duration> {
    state().arm(now, interval, wait)
}

/// No present inherits an earlier flip's gate.
pub(super) fn disarm() {
    state().pending = None;
}

/// The gate of the flip before this present, taken once.
pub(crate) fn take_gate() -> Option<Gate> {
    state().pending.take()
}

impl Gate {
    /// Right before the swap chain's Present, all else done.
    pub(crate) fn wait(self) {
        let ready = Instant::now();
        // (Counts a flip that woke late: the reserve has to cover it too.)
        state().observe(ready.saturating_duration_since(self.released), ready);
        if ready < self.deadline {
            let _zones = crate::submitzones::enter(crate::submitzones::Place::FrameWait);
            super::sleep_precisely(self.deadline - ready);
        }
        // The adaptive pacer, if it runs, counts from present to present.
        super::release_pacer();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    fn fresh() -> State {
        State {
            pending: None,
            peak: INITIAL,
            last: None,
        }
    }

    #[test]
    fn the_split_keeps_the_deadline_and_never_adds_to_the_wait() {
        let now = Instant::now();
        for wait in [0, 1, 4, 5, 20, 33].map(MS) {
            let mut s = fresh();
            let first = s.arm(now, MS(33), wait).unwrap();
            let gate = s.pending.take().unwrap();
            assert!(first <= wait);
            assert!(wait - first <= INITIAL + MARGIN);
            assert_eq!((gate.released, gate.deadline), (now + first, now + wait));
        }
        let mut s = fresh();
        assert!(s.arm(now, MS(33), MS(20)).is_some());
        assert_eq!(s.arm(now, MS(3), MS(2)), None);
        assert!(s.pending.is_none(), "an earlier gate is dropped");
    }

    #[test]
    fn the_reserve_learns_is_bounded_and_forgets_after_a_gap() {
        let now = Instant::now();
        let reserve = |s: &mut State, at, interval| MS(30) - s.arm(at, interval, MS(30)).unwrap();
        let mut s = fresh();
        assert_eq!(reserve(&mut s, now, MS(33)), INITIAL + MARGIN);
        s.observe(MS(40), now);
        assert_eq!(reserve(&mut s, now, MS(33)), MAX);
        assert_eq!(reserve(&mut s, now, MS(8)), MS(8) * 55 / 100);
        for _ in 0..2_000 {
            s.observe(Duration::from_micros(500), now);
        }
        assert_eq!(reserve(&mut s, now + GAP, MS(33)), MIN);
        assert_eq!(reserve(&mut s, now + GAP + MS(1), MS(33)), INITIAL + MARGIN);
    }
}
