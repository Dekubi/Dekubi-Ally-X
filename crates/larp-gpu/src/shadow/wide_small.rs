//! `LARP_WIDE_SMALL=1` (off by default; upstream: on): a call of
//! [`super::wide_priced`] is priced by its work. Ported from Larp More Better 0.9.0.
//!
//! Each caller gives an estimate of its work ([`Work`]: its items and its
//! bytes, each kind with its weight), and:
//! - under the fan-out's price ([`THRESHOLD_NS`]) the call runs on the
//!   calling thread, as a call of one job always did;
//! - above it, one helper is woken for each [`SHARE_NS`] of work, one at
//!   least, at most the threads kept and one fewer than the jobs.
//!
//! Off, every call is as before: every helper woken (`notify_all`).
//!
//! Why it is safe: either way the call returns only when every job is done
//! (the calling thread takes from the queue whatever no helper took, then
//! waits for those taken), so fewer helpers woken only moves jobs to the
//! calling thread. Why it pays: a submission's flush of four small copies
//! woke every kept thread (2 to 6 of them), and the wakes and the join cost
//! the submitting thread more than the refreshes themselves.

/// The fan-out's price: under this much work (nanoseconds, all threads'
/// sum) a call runs here. The submitting thread pays some microseconds a
/// helper woken, and a woken helper starts 4-21 us later.
pub(crate) const THRESHOLD_NS: u64 = 60_000;

/// Above [`THRESHOLD_NS`], a helper is woken for each this much work.
pub(crate) const SHARE_NS: u64 = 60_000;

// The weights, in nanoseconds of work an item and picoseconds a byte. They
// lean long: work wrongly run here costs the submitting thread its whole
// length, work wrongly spread only the fan-out's price.

/// A copy's refresh (the write watch asked, the guards' books and lock, the
/// pages written read in): about 1 us idle, about 15 while the title runs.
const SPAN_NS: u64 = 10_000;
/// A byte of a copy's refreshed range.
const SPAN_PS: u64 = 100;
/// A piece of memory copied or compared, beyond its bytes: as a refresh.
const PIECE_NS: u64 = SPAN_NS;
/// A byte copied or compared in memory (10 GB/s).
const COPY_PS: u64 = 100;

/// A call's work, estimated by its caller: nanoseconds, all threads' sum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Work(pub(crate) u64);

/// `count` items of `ns` each and `bytes` of `ps` picoseconds each.
fn weigh(count: usize, ns: u64, bytes: usize, ps: u64) -> u64 {
    (count as u64)
        .saturating_mul(ns)
        .saturating_add((bytes as u64).saturating_mul(ps) / 1000)
}

impl Work {
    /// `count` copies' refreshes of `bytes` in all.
    pub(crate) fn refreshes(count: usize, bytes: usize) -> Work {
        Work(weigh(count, SPAN_NS, bytes, SPAN_PS))
    }

    /// `count` pieces of memory copied or compared, `bytes` in all.
    pub(crate) fn bytes(count: usize, bytes: usize) -> Work {
        Work(weigh(count, PIECE_NS, bytes, COPY_PS))
    }
}

/// Where a call's jobs run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Plan {
    /// All on the calling thread.
    Here,
    /// This many helpers woken; the calling thread takes what they do not.
    Wake(usize),
}

/// Where a call of `jobs` jobs of `work` runs, `threads` kept.
pub(crate) fn plan(work: Work, jobs: usize, threads: usize) -> Plan {
    if jobs < 2 {
        return Plan::Here;
    }
    let most = (jobs - 1).min(threads);
    if work.0 < THRESHOLD_NS {
        Plan::Here
    } else {
        Plan::Wake(((work.0 / SHARE_NS) as usize).clamp(1, most.max(1)))
    }
}

/// Whether the switch is on: read once.
pub(crate) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_WIDE_SMALL").is_ok_and(|v| v.trim() == "1"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_work_stays_here_and_large_work_wakes_its_share() {
        let plan = |work: Work, jobs: usize| plan(work, jobs, 3);
        let priced = |n: u64| Work(n * THRESHOLD_NS);
        assert_eq!(plan(Work::refreshes(5, 5 * 256), 5), Plan::Here);
        assert_eq!(plan(Work::refreshes(60, 60 << 12), 60), Plan::Wake(3));
        assert_eq!(plan(Work::bytes(2, 256 << 10), 2), Plan::Here);
        assert_ne!(plan(Work::bytes(2, 1 << 20), 2), Plan::Here);
        assert_eq!(plan(priced(1), 100), Plan::Wake(1));
        assert_eq!(plan(priced(2), 100), Plan::Wake(2));
        assert_eq!(plan(priced(1000), 2), Plan::Wake(1), "one fewer than the jobs");
        assert_eq!(plan(priced(1000), 1), Plan::Here);
        assert_eq!(plan(Work::bytes(usize::MAX, usize::MAX), 100), Plan::Wake(3));
    }

    #[test]
    fn a_call_here_runs_every_job_and_then_passes_on_the_first_panic() {
        let ran = std::cell::Cell::new(0);
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            super::super::wide_here(vec![1, 2, 3], |n| {
                ran.set(ran.get() + 1);
                assert_ne!(n, 1, "first");
            });
        }));
        assert!(caught.is_err());
        assert_eq!(ran.get(), 3);
    }
}
