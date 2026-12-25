//! Logs what the exception handler recovered. The handler may have interrupted a thread that holds the logger's
//! or the allocator's lock, so it only counts and wakes this thread, started beforehand.

use std::sync::OnceLock;

static REPORTER: OnceLock<Option<std::thread::Thread>> = OnceLock::new();

/// Starts the thread, once. Call it where a recovery is armed.
pub(crate) fn start() {
    REPORTER.get_or_init(|| {
        std::thread::Builder::new()
            .name("larp-fault-notes".into())
            .spawn(|| {
                let (mut batches, mut scripts) = (0, [0; 4]);
                loop {
                    std::thread::park();
                    crate::frame_batch_take::say(&mut batches);
                    crate::script_guard::say(&mut scripts);
                }
            })
            .inspect_err(|error| tracing::warn!(%error, "no log of recovered title faults"))
            .ok()
            .map(|handle| handle.thread().clone())
    });
}

/// Has the thread look for something new. No lock and no allocation: for the handler.
pub(crate) fn wake() {
    if let Some(Some(thread)) = REPORTER.get() {
        thread.unpark();
    }
}

/// Whether the `n`th event is worth a line when `said` were already told: each of the first eight, then each
/// doubling.
pub(crate) fn worth_a_line(n: u64, said: u64) -> bool {
    n > said && (said < 8 || n >= 2 * said)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_the_first_eight_and_then_each_doubling() {
        let mut said = 0;
        let told: Vec<u64> = (1..=40)
            .filter(|&n| {
                let new = worth_a_line(n, said);
                if new {
                    said = n;
                }
                new
            })
            .collect();
        assert_eq!(told, [1, 2, 3, 4, 5, 6, 7, 8, 16, 32]);
    }
}
