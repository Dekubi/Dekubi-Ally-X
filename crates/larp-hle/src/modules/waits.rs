//! The title's `Sleep`, passed to the host with the call's place in the
//! title noted for the frame's waits (`larp_gpu::framewaits`): its
//! polls sleep where its render thread ends a frame and where one of its
//! pools has run out, and only the place tells those apart.
//!
//! One `Sleep(0)` is not passed on once the host asks for that
//! ([`skip_task_yield_at`]): a yield the title makes in the middle of a
//! recording task, at a place whose code the host has verified. The call
//! returns at once, as `Sleep(0)` does when no other thread is ready, and
//! nothing else the title does there changes.
#![allow(non_snake_case)]

use std::hint::spin_loop;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HANDLE, WAIT_TIMEOUT};
use windows_sys::Win32::System::Threading::{
    WaitForSingleObject as host_wait_for_single_object,
    WaitForSingleObjectEx as host_wait_for_single_object_ex,
};

use std::cell::Cell;
use std::marker::PhantomData;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

use super::apu::workers;
use crate::{HleModule, hle_export, runtime};

/// The place of the `Sleep(0)` a recording task skips (the return address's
/// offset in the title's image); 0: none.
static TASK_YIELD_PLACE: AtomicUsize = AtomicUsize::new(0);
static TASK_YIELDS_SKIPPED: AtomicU64 = AtomicU64::new(0);

thread_local! {
    /// This thread is inside a recording task ([`RecordingTask`]).
    static IN_RECORDING_TASK: Cell<bool> = const { Cell::new(false) };
}

/// From now on a `Sleep(0)` that returns to `place` (an offset in the
/// title's image) returns at once on a thread inside a [`RecordingTask`].
/// The caller has verified the title's code at that place; 0 turns it off.
pub fn skip_task_yield_at(place: usize) {
    TASK_YIELD_PLACE.store(place, Relaxed);
}

/// The `Sleep(0)` calls skipped so far.
pub fn task_yields_skipped() -> u64 {
    TASK_YIELDS_SKIPPED.load(Relaxed)
}

/// The calling thread runs a recording task of the title until this is
/// dropped: the only time [`skip_task_yield_at`]'s place is honoured.
pub struct RecordingTask {
    was: bool,
    /// Entered and left on one thread.
    _thread: PhantomData<*const ()>,
}

impl RecordingTask {
    pub fn enter() -> Self {
        Self { was: IN_RECORDING_TASK.replace(true), _thread: PhantomData }
    }
}

impl Drop for RecordingTask {
    fn drop(&mut self) {
        IN_RECORDING_TASK.set(self.was);
    }
}

/// Whether `Sleep(ms)` from `place` is the yield to skip: a `Sleep(0)`
/// only, at the armed place only, inside a recording task only.
#[inline]
fn is_task_yield(ms: u32, place: usize, armed: usize, in_task: bool) -> bool {
    ms == 0 && armed != 0 && place == armed && in_task
}

/// True if this call is skipped, which it then counts.
#[inline]
fn skip_task_yield(ms: u32, place: usize) -> bool {
    if ms != 0 {
        return false;
    }
    let armed = TASK_YIELD_PLACE.load(Relaxed);
    if armed == 0 || !is_task_yield(ms, place, armed, IN_RECORDING_TASK.get()) {
        return false;
    }
    let n = TASK_YIELDS_SKIPPED.fetch_add(1, Relaxed) + 1;
    if n == 1 || (n >= 4096 && n.is_power_of_two()) {
        tracing::info!("waits: Sleep(0) at title+{place:#x} skipped inside a recording task (skipped={n})");
    }
    true
}

/// `Sleep(ms)`: the return address is the place, and it is on the stack
/// only here, before any frame of ours.
#[unsafe(naked)]
extern "system" fn Sleep(_ms: u32) {
    core::arch::naked_asm!("mov rdx, [rsp]", "jmp {from}", from = sym sleep_from::<false>)
}

// Choose the entry point when registering imports. Regular Sleep calls
// have no audio bookkeeping, TLS lookups or extra timing checks.
#[unsafe(naked)]
extern "system" fn timed_Sleep(_ms: u32) {
    core::arch::naked_asm!("mov rdx, [rsp]", "jmp {from}", from = sym sleep_from::<true>)
}

/// `Sleep(ms)` called from `caller`.
extern "system" fn sleep_from<const TIMED: bool>(ms: u32, caller: usize) {
    // An offset past the image's end is a caller above the title, and
    // reads as one.
    let place = runtime::main_image()
        .and_then(|base| caller.checked_sub(base))
        .unwrap_or(0);
    if skip_task_yield(ms, place) {
        return;
    }
    let sleep = || {
        if !(audio_pacer_wait(place, ms) && precise_sleep(ms)) {
            // SAFETY: plain wait.
            unsafe { windows_sys::Win32::System::Threading::Sleep(ms) };
        }
    };
    larp_gpu::framewaits::title_sleep(place, ms, || {
        if TIMED {
            workers::timed_sleep(place, ms, sleep);
        } else {
            sleep();
        }
    });
}

/// The two calls (return addresses) with which the title's audio threads pace themselves. Its polls, `Sleep(0)`
/// and long waits stay as they are.
fn audio_pacer_wait(place: usize, ms: u32) -> bool {
    matches!(place, 0x1E9_51BB | 0x43A_E2AD) && (1..=10).contains(&ms)
}

struct PreciseTimer(HANDLE);

impl PreciseTimer {
    fn open() -> Option<Self> {
        use windows_sys::Win32::System::Threading::{CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW};
        const SYNCHRONIZE_AND_MODIFY: u32 = 0x0010_0002;
        if !larp_gpu::startup::var("LARP_AUDIO_PACER_HIRES").is_ok_and(|v| v.trim() == "1") {
            return None;
        }
        // SAFETY: an unnamed timer that resets itself.
        let timer = unsafe {
            CreateWaitableTimerExW(
                std::ptr::null(),
                std::ptr::null(),
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                SYNCHRONIZE_AND_MODIFY,
            )
        };
        (!timer.is_null()).then_some(Self(timer))
    }

    /// Whether `ms` were waited.
    fn wait(&self, ms: u32) -> bool {
        use windows_sys::Win32::System::Threading::{INFINITE, SetWaitableTimer};
        // Negative: from now, in 100 ns.
        let due = -i64::from(ms) * 10_000;
        // SAFETY: a timer of this thread's own.
        unsafe {
            SetWaitableTimer(self.0, &due, 0, None, std::ptr::null(), 0) != 0
                && host_wait_for_single_object(self.0, INFINITE) == 0
        }
    }
}

impl Drop for PreciseTimer {
    fn drop(&mut self) {
        // SAFETY: a handle of ours, closed once.
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0) };
    }
}

/// `LARP_AUDIO_PACER_HIRES=1` (off here, on in Larp More Better 0.9.0): those waits on a high-resolution timer.
/// `Sleep(1)` can take a whole tick of the system's timer, and the mixer then starts late.
fn precise_sleep(ms: u32) -> bool {
    thread_local! {
        static TIMER: Option<PreciseTimer> = PreciseTimer::open();
    }
    TIMER.try_with(|timer| timer.as_ref().is_some_and(|timer| timer.wait(ms))).unwrap_or(false)
}

#[cfg(test)]
#[test]
fn only_the_audio_threads_short_waits_are_precise() {
    for place in [0x1E9_51BB, 0x43A_E2AD] {
        assert!(audio_pacer_wait(place, 1) && audio_pacer_wait(place, 10));
        assert!(!audio_pacer_wait(place, 0) && !audio_pacer_wait(place, 11));
        assert!(!audio_pacer_wait(place + 1, 1));
    }
}

const MAX_WAIT_SPIN_US: u32 = 200;

/// Poll cadence while the title's wait is in its short spin window.
const WAIT_POLL_INTERVAL: Duration = Duration::from_micros(1);

/// Default spin window (us) on CPUs with <= 8 physical cores (<= 16 logical CPUs)
/// when `LARP_WAIT_SPIN_US` is unset. Measured +3-5% fps in clean A/B on 6C/12T.
const AUTO_WAIT_SPIN_US: u32 = 50;

/// Logical-CPU ceiling for the Auto spin default (covers up to 8C/16T).
const AUTO_WAIT_SPIN_MAX_LOGICAL_CPUS: usize = 16;

/// Auto default spin window when `LARP_WAIT_SPIN_US` is unset.
fn auto_default_wait_spin_us(logical_cpus: usize) -> u32 {
    if logical_cpus > 0 && logical_cpus <= AUTO_WAIT_SPIN_MAX_LOGICAL_CPUS {
        AUTO_WAIT_SPIN_US
    } else {
        0
    }
}

/// Parse the spin window. Explicit values (including `0`) always override Auto;
/// malformed values keep polling off.
fn parse_wait_spin_us(raw: Option<&str>, logical_cpus: usize) -> u32 {
    match raw {
        Some(value) => value
            .trim()
            .parse::<u32>()
            .unwrap_or(0)
            .min(MAX_WAIT_SPIN_US),
        None => auto_default_wait_spin_us(logical_cpus),
    }
}

/// The spin window is fixed at module initialization, before title imports are resolved.
fn wait_spin_us() -> u32 {
    static SPIN_US: OnceLock<u32> = OnceLock::new();
    *SPIN_US.get_or_init(|| {
        let raw = std::env::var("LARP_WAIT_SPIN_US").ok();
        let logical_cpus = std::thread::available_parallelism()
            .map(std::num::NonZeroUsize::get)
            .unwrap_or(0);
        let requested = raw
            .as_deref()
            .and_then(|value| value.trim().parse::<u32>().ok());
        let spin_us = parse_wait_spin_us(raw.as_deref(), logical_cpus);

        if let Some(requested) = requested {
            if requested > MAX_WAIT_SPIN_US {
                tracing::warn!(
                    requested_us = requested,
                    max_us = MAX_WAIT_SPIN_US,
                    "LARP_WAIT_SPIN_US was clamped"
                );
            }
        } else if raw.is_some() {
            tracing::warn!("invalid LARP_WAIT_SPIN_US; wait polling remains disabled");
        }

        if spin_us != 0 {
            let source = if raw.is_some() { "env" } else { "auto" };
            tracing::info!(
                spin_us,
                source,
                logical_cpus,
                "title wait polling enabled (non-alertable single-object waits)"
            );
        }
        spin_us
    })
}

/// Poll a waitable object briefly before making the requested blocking wait.
///
/// A zero-timeout wait is not a peek: if the object is signaled, the call
/// performs the normal acquisition/auto-reset and that result belongs to
/// the caller. Only WAIT_TIMEOUT is safe to retry. If the object is signaled
/// after the last poll, it remains signaled for the final blocking wait.
///
/// A finite timeout can be extended by the spin window plus one in-flight poll;
/// INFINITE remains infinite because internal WAIT_TIMEOUT results are never returned.
#[inline]
fn wait_with_spin(timeout_ms: u32, spin_us: u32, mut wait: impl FnMut(u32) -> u32) -> u32 {
    if timeout_ms == 0 || spin_us == 0 {
        return wait(timeout_ms);
    }

    let deadline = Instant::now() + Duration::from_micros(u64::from(spin_us));
    let mut first_poll = true;
    loop {
        if !first_poll && Instant::now() >= deadline {
            break;
        }
        first_poll = false;

        let result = wait(0);
        if result != WAIT_TIMEOUT {
            return result;
        }

        let now = Instant::now();
        if now >= deadline {
            break;
        }

        let next_poll = now + WAIT_POLL_INTERVAL;
        while {
            let now = Instant::now();
            now < next_poll && now < deadline
        } {
            spin_loop();
        }
    }

    wait(timeout_ms)
}

/// Alertable waits are passed straight through so APC delivery remains exactly
/// the host API's responsibility.
#[inline]
fn wait_ex_with_spin(
    timeout_ms: u32,
    spin_us: u32,
    alertable: i32,
    mut wait: impl FnMut(u32, i32) -> u32,
) -> u32 {
    if alertable != 0 {
        return wait(timeout_ms, alertable);
    }

    wait_with_spin(timeout_ms, spin_us, |timeout| wait(timeout, alertable))
}

/// The title's WaitForSingleObject, with the optional poll-before-block path.
extern "system" fn WaitForSingleObject(handle: HANDLE, timeout_ms: u32) -> u32 {
    wait_with_spin(timeout_ms, wait_spin_us(), |timeout| unsafe {
        host_wait_for_single_object(handle, timeout)
    })
}

/// The title's WaitForSingleObjectEx; alertable waits are never polled.
extern "system" fn WaitForSingleObjectEx(handle: HANDLE, timeout_ms: u32, alertable: i32) -> u32 {
    wait_ex_with_spin(
        timeout_ms,
        wait_spin_us(),
        alertable,
        |timeout, alertable| unsafe { host_wait_for_single_object_ex(handle, timeout, alertable) },
    )
}

pub(crate) fn module() -> HleModule {
    let mut export = hle_export!(Sleep);
    if workers::timing_enabled() {
        export.address = timed_Sleep as *const () as usize;
    }
    let mut exports = vec![export];
    if wait_spin_us() != 0 {
        exports.push(hle_export!(WaitForSingleObject));
        exports.push(hle_export!(WaitForSingleObjectEx));
    }
    HleModule {
        name: "waits",
        dlls: &["kernel32.dll", "kernelbase.dll", "api-ms-win-core-synch-*"],
        exports,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: usize = 0x0098_6B03;

    #[test]
    fn only_the_armed_zero_sleep_inside_a_recording_task_is_a_task_yield() {
        assert!(is_task_yield(0, AT, AT, true));
        // A sleep of any length is the title's to make.
        assert!(!is_task_yield(1, AT, AT, true));
        assert!(!is_task_yield(u32::MAX, AT, AT, true));
        // Another place, and a caller outside the title's image (place 0).
        assert!(!is_task_yield(0, AT + 1, AT, true));
        assert!(!is_task_yield(0, AT - 5, AT, true));
        assert!(!is_task_yield(0, 0, AT, true));
        // The same place outside a recording task.
        assert!(!is_task_yield(0, AT, AT, false));
        // Not armed.
        assert!(!is_task_yield(0, AT, 0, true));
        assert!(!is_task_yield(0, 0, 0, true));
    }

    // The only test that arms the process-wide place or skips a yield.
    #[test]
    fn skipped_yields_are_counted_and_the_scope_ends_with_the_task() {
        let before = task_yields_skipped();
        {
            let _task = RecordingTask::enter();
            assert!(!skip_task_yield(0, AT), "not armed");
        }
        skip_task_yield_at(AT);
        assert!(!skip_task_yield(0, AT), "outside a task");
        {
            let _task = RecordingTask::enter();
            assert!(skip_task_yield(0, AT));
            assert!(skip_task_yield(0, AT));
            assert!(!skip_task_yield(1, AT));
            assert!(!skip_task_yield(0, AT + 4));
            {
                let _inner = RecordingTask::enter();
                assert!(skip_task_yield(0, AT));
            }
            // Leaving an inner scope does not end the outer one.
            assert!(skip_task_yield(0, AT));
            // The scope is this thread's alone.
            assert!(!std::thread::spawn(|| skip_task_yield(0, AT)).join().unwrap());
        }
        assert!(!skip_task_yield(0, AT), "the task is over");
        assert_eq!(task_yields_skipped(), before + 4);

        skip_task_yield_at(0);
        let _task = RecordingTask::enter();
        assert!(!skip_task_yield(0, AT), "turned off");
        assert_eq!(task_yields_skipped(), before + 4);
    }
}


#[cfg(test)]
mod spin_tests {
    use super::*;
    use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::{
        CreateEventW, CreateMutexW, ReleaseMutex, SetEvent,
    };

    #[test]
    fn spin_setting_auto_defaults_by_cpu_count_and_is_bounded() {
        assert_eq!(parse_wait_spin_us(None, 12), AUTO_WAIT_SPIN_US);
        assert_eq!(parse_wait_spin_us(None, 16), AUTO_WAIT_SPIN_US);
        assert_eq!(parse_wait_spin_us(None, 24), 0);
        assert_eq!(parse_wait_spin_us(None, 0), 0);
        assert_eq!(parse_wait_spin_us(Some("0"), 12), 0);
        assert_eq!(parse_wait_spin_us(Some(" 50 "), 24), 50);
        assert_eq!(parse_wait_spin_us(Some("200"), 12), 200);
        assert_eq!(parse_wait_spin_us(Some("201"), 12), MAX_WAIT_SPIN_US);
        assert_eq!(parse_wait_spin_us(Some("not-a-number"), 12), 0);
    }

    #[test]
    fn signaled_poll_result_is_returned_without_a_second_wait() {
        let mut calls = Vec::new();
        let result = wait_with_spin(100, 50, |timeout| {
            calls.push(timeout);
            WAIT_OBJECT_0
        });

        assert_eq!(result, WAIT_OBJECT_0);
        assert_eq!(calls, [0]);
    }

    #[test]
    fn zero_timeout_is_not_extended_by_the_spin_window() {
        let mut calls = Vec::new();
        let result = wait_with_spin(0, 50, |timeout| {
            calls.push(timeout);
            WAIT_TIMEOUT
        });

        assert_eq!(result, WAIT_TIMEOUT);
        assert_eq!(calls, [0]);
    }

    #[test]
    fn disabled_spin_uses_the_original_timeout_once() {
        let mut calls = Vec::new();
        let result = wait_with_spin(17, 0, |timeout| {
            calls.push(timeout);
            WAIT_TIMEOUT
        });

        assert_eq!(result, WAIT_TIMEOUT);
        assert_eq!(calls, [17]);
    }

    #[test]
    fn final_wait_keeps_the_callers_original_timeout() {
        for original_timeout in [17, u32::MAX] {
            let mut calls = Vec::new();
            let result = wait_with_spin(original_timeout, 1, |timeout| {
                calls.push(timeout);
                if timeout == 0 {
                    WAIT_TIMEOUT
                } else {
                    WAIT_OBJECT_0
                }
            });

            assert_eq!(result, WAIT_OBJECT_0);
            assert_eq!(calls.first(), Some(&0));
            assert_eq!(calls.last(), Some(&original_timeout));
        }
    }

    #[test]
    fn non_timeout_statuses_are_returned_without_retrying() {
        for status in [0x80, u32::MAX] {
            let mut calls = 0;
            let result = wait_with_spin(17, 50, |_| {
                calls += 1;
                status
            });

            assert_eq!(result, status);
            assert_eq!(calls, 1);
        }
    }

    #[test]
    fn alertable_waits_bypass_polling() {
        let mut calls = Vec::new();
        let result = wait_ex_with_spin(17, 50, 1, |timeout, alertable| {
            calls.push((timeout, alertable));
            WAIT_TIMEOUT
        });

        assert_eq!(result, WAIT_TIMEOUT);
        assert_eq!(calls, [(17, 1)]);
    }

    #[test]
    fn auto_reset_event_poll_consumes_the_signal_exactly_once() {
        // SAFETY: create and close an event owned by this test.
        let event = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
        assert!(!event.is_null());
        // SAFETY: event is valid and owned by this test.
        assert_ne!(unsafe { SetEvent(event) }, 0);

        let result = wait_ex_with_spin(u32::MAX, 50, 0, |timeout, alertable| unsafe {
            host_wait_for_single_object_ex(event, timeout, alertable)
        });
        assert_eq!(result, WAIT_OBJECT_0);

        // The successful poll was the caller's wait and consumed the auto-reset
        // signal; it must not be consumed a second time.
        // SAFETY: event remains valid until CloseHandle below.
        assert_eq!(
            unsafe { host_wait_for_single_object(event, 0) },
            WAIT_TIMEOUT
        );
        // SAFETY: close the handle created above.
        assert_ne!(unsafe { CloseHandle(event) }, 0);
    }

    #[test]
    fn abandoned_mutex_result_is_returned_and_ownership_is_granted_once() {
        // SAFETY: create and close a mutex owned by this test.
        let mutex = unsafe { CreateMutexW(std::ptr::null(), 0, std::ptr::null()) };
        assert!(!mutex.is_null());

        let mutex_handle = mutex as usize;
        let owner = std::thread::spawn(move || {
            // SAFETY: the parent keeps the mutex handle open until this thread joins.
            assert_eq!(
                unsafe { host_wait_for_single_object(mutex_handle as HANDLE, u32::MAX) },
                WAIT_OBJECT_0
            );
            // Exiting while owning the mutex deliberately makes it abandoned.
        });
        owner.join().expect("mutex owner thread");

        let mut calls = Vec::new();
        let result = wait_ex_with_spin(1_000, 50, 0, |timeout, alertable| {
            calls.push(timeout);
            // SAFETY: the mutex remains valid and is not owned by another thread.
            unsafe { host_wait_for_single_object_ex(mutex, timeout, alertable) }
        });

        assert_eq!(result, 0x80); // WAIT_ABANDONED_0
        assert_eq!(calls, [0]);
        // SAFETY: WAIT_ABANDONED granted ownership to this thread.
        assert_ne!(unsafe { ReleaseMutex(mutex) }, 0);
        // SAFETY: close the mutex created above.
        assert_ne!(unsafe { CloseHandle(mutex) }, 0);
    }

    #[test]
    fn signal_after_the_spin_window_is_seen_by_the_final_wait() {
        // SAFETY: create an event shared with the signaling test thread.
        let event = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
        assert!(!event.is_null());

        let signal_handle = event as usize;
        let signaler = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(5));
            // SAFETY: the parent keeps the event alive until this thread joins.
            assert_ne!(unsafe { SetEvent(signal_handle as HANDLE) }, 0);
        });

        let result = wait_ex_with_spin(1_000, 50, 0, |timeout, alertable| unsafe {
            host_wait_for_single_object_ex(event, timeout, alertable)
        });
        assert_eq!(result, WAIT_OBJECT_0);
        signaler.join().expect("event signaler thread");

        // SAFETY: close the handle created above after the signaler has joined.
        assert_ne!(unsafe { CloseHandle(event) }, 0);
    }
}
