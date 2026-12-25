//! Protects a whole urgent read of the first two workers with one priority change in each
//! direction, so the threads that make the frame cannot stop it half way (VODKA 0.9.1,
//! skuza-oss, GPL-3.0-or-later). The two share 60 ms of time outside file reads in any 100 ms;
//! a read already let in may run over. A read past the allowance follows [`super::urgent`].

use super::{Destination, Job, default_on, rises, set_priority};
use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use windows_sys::Win32::System::Threading::THREAD_PRIORITY_HIGHEST;

const LIMIT: Duration = Duration::from_millis(60);
const WINDOW: Duration = Duration::from_millis(100);
const READERS: usize = 2;

/// `LARP_DSTORAGE_SHIELD` (on by default, off with `LARP_DSTORAGE_PRIORITY=0`).
pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        rises() && default_on(std::env::var("LARP_DSTORAGE_SHIELD").ok().as_deref())
    })
}

pub(super) fn eligible(reader: usize, job: &Job) -> bool {
    reader < READERS
        && (job.class >= 2 || job.aged || matches!(job.into, Some(Destination::Buffer(_))))
}

struct Budget {
    spent: Duration,
    charges: VecDeque<(Instant, Duration)>,
}

impl Budget {
    const fn new() -> Self {
        Self { spent: Duration::ZERO, charges: VecDeque::new() }
    }

    fn available(&mut self, now: Instant) -> bool {
        while let Some(&(end, cost)) = self.charges.front() {
            if now.saturating_duration_since(end) < WINDOW {
                break;
            }
            self.charges.pop_front();
            self.spent -= cost;
        }
        self.spent < LIMIT
    }

    fn charge(&mut self, now: Instant, wall: Duration, file: Duration) {
        let cost = wall.saturating_sub(file);
        self.spent += cost;
        self.charges.push_back((now, cost));
    }
}

/// Never taken while the scheduler's lanes are held.
static BUDGET: Mutex<Budget> = Mutex::new(Budget::new());

thread_local! {
    /// When this worker's protection began, and its time in file reads since.
    static ACTIVE: Cell<Option<(Instant, Duration)>> = const { Cell::new(None) };
}

/// Runs one file read; its time is not charged (the thread sleeps in it).
pub(super) fn file_read<T>(read: impl FnOnce() -> T) -> T {
    let Some((start, file)) = ACTIVE.get() else {
        return read();
    };
    let before = Instant::now();
    let result = read();
    ACTIVE.set(Some((start, file + before.elapsed())));
    result
}

/// This worker's protection; dropping it (an unwind too) ends it. Not `Send`.
pub(super) struct Guard(std::marker::PhantomData<*mut ()>);

/// Protects this worker, unless the allowance is spent.
pub(super) fn raise() -> Option<Guard> {
    let mut budget = BUDGET.lock().unwrap_or_else(|e| e.into_inner());
    let available = budget.available(Instant::now());
    drop(budget);
    (available && set_priority(THREAD_PRIORITY_HIGHEST)).then(|| {
        ACTIVE.set(Some((Instant::now(), Duration::ZERO)));
        Guard(std::marker::PhantomData)
    })
}

/// Locks `mutex`, giving up the protection first if that would wait: its holder may be a worker
/// below normal priority.
pub(super) fn lock<'a, T>(mutex: &'a Mutex<T>, guard: &mut Option<Guard>) -> MutexGuard<'a, T> {
    match mutex.try_lock() {
        Ok(locked) => locked,
        Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => {
            drop(guard.take());
            mutex.lock().unwrap_or_else(|e| e.into_inner())
        }
    }
}

/// Sleeps before a read is tried again, without protection from there on.
pub(super) fn retry_wait(delay: Duration) {
    end();
    std::thread::sleep(delay);
}

fn end() {
    if let Some((start, file)) = ACTIVE.take() {
        // Going down can itself take the processor away: stop the clock first.
        let wall = start.elapsed();
        set_priority(super::BASE.get());
        let mut budget = BUDGET.lock().unwrap_or_else(|e| e.into_inner());
        budget.charge(Instant::now(), wall, file);
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        end();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, GetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL, THREAD_PRIORITY_NORMAL,
    };

    fn priority() -> i32 {
        // SAFETY: the pseudo-handle is the test's own thread.
        unsafe { GetThreadPriority(GetCurrentThread()) }
    }

    /// One thread for all of it: the allowance is the process's.
    #[test]
    fn protection_ends_on_drop_retry_contention_and_unwind() {
        std::thread::spawn(|| {
            let guard = raise();
            assert!(guard.is_some());
            assert_eq!(file_read(priority), THREAD_PRIORITY_HIGHEST);
            drop(guard);
            assert_eq!(priority(), THREAD_PRIORITY_BELOW_NORMAL);

            // An urgent read keeps the title's priority for the landing after it.
            super::super::set_raised(true);
            let guard = raise();
            assert!(guard.is_some());
            retry_wait(Duration::ZERO);
            assert_eq!(priority(), THREAD_PRIORITY_NORMAL);
            drop(guard);
            super::super::set_raised(false);

            let guard = raise();
            retry_wait(Duration::ZERO);
            assert_eq!(priority(), THREAD_PRIORITY_BELOW_NORMAL);
            drop(guard);

            let mutex = Mutex::new(());
            let mut guard = raise();
            drop(lock(&mutex, &mut guard));
            assert!(guard.is_some());
            let held = mutex.lock().unwrap();
            std::thread::scope(|scope| {
                let waiter = scope.spawn(|| {
                    let mut guard = raise();
                    drop(lock(&mutex, &mut guard));
                    (guard.is_none(), priority())
                });
                std::thread::sleep(Duration::from_millis(20));
                drop(held);
                assert_eq!(waiter.join().unwrap(), (true, THREAD_PRIORITY_BELOW_NORMAL));
            });
            drop(guard);

            let unwound = std::panic::catch_unwind(|| {
                let _guard = raise();
                panic!("unwinds through the guard");
            });
            assert!(unwound.is_err());
            assert_eq!(priority(), THREAD_PRIORITY_BELOW_NORMAL);
        })
        .join()
        .unwrap();
    }

    #[test]
    fn the_allowance_rolls_and_leaves_file_time_out() {
        let mut budget = Budget::new();
        let at = Instant::now();
        let ms = Duration::from_millis;
        budget.charge(at, ms(90), ms(50));
        assert!(budget.available(at + ms(20)));
        budget.charge(at + ms(30), ms(24), ms(3));
        assert!(!budget.available(at + ms(99)));
        assert!(budget.available(at + ms(100)));
        assert_eq!(budget.spent, ms(21));
    }
}
