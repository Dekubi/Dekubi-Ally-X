//! Adapted from Larp More Better 0.9.0 Moonshot (GPL-3.0-or-later).
//! Deduplicate concurrent host copy creation in `shadow::lookup`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// `LARP_ONE_MAKER` (on by default; `0`/`off`/`false`/`no` disables).
pub(crate) fn one_maker_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = !std::env::var("LARP_ONE_MAKER").is_ok_and(|v| {
            matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no")
        });
        tracing::info!(
            on,
            "one maker: deduplicate concurrent host copy creation in shadow::lookup (LARP_ONE_MAKER)"
        );
        on
    })
}

type MakeKey = (u64, u64, usize, bool);

struct Making {
    keys: Mutex<HashMap<MakeKey, u32>>,
    done: Condvar,
}

fn making() -> &'static Making {
    static M: OnceLock<Making> = OnceLock::new();
    M.get_or_init(|| Making {
        keys: Mutex::new(HashMap::new()),
        done: Condvar::new(),
    })
}

thread_local! {
    /// Keys this thread is already making (prevents nested self-deadlock).
    static MINE: RefCell<Vec<MakeKey>> = const { RefCell::new(Vec::new()) };
}

pub(crate) struct MakerGuard {
    key: MakeKey,
    _thread: std::marker::PhantomData<std::rc::Rc<()>>,
}

impl Drop for MakerGuard {
    fn drop(&mut self) {
        let m = making();
        {
            let mut keys = m.keys.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(n) = keys.get_mut(&self.key) {
                *n -= 1;
                if *n == 0 {
                    keys.remove(&self.key);
                }
            }
        }
        MINE.with(|v| {
            let mut v = v.borrow_mut();
            if let Some(at) = v.iter().rposition(|k| *k == self.key) {
                v.remove(at);
            }
        });
        m.done.notify_all();
    }
}

pub(crate) enum Turn {
    Make(Option<MakerGuard>),
    Waited,
}

/// Deduplicates concurrent `shadow::lookup` copy creation for `(start, end, object, in_class)`.
pub(crate) fn turn(start: u64, end: u64, object: usize, in_class: bool) -> Turn {
    if !one_maker_on() {
        return Turn::Make(None);
    }
    acquire((start, end, object, in_class), || {})
}

fn acquire(key: MakeKey, on_contention: impl FnOnce()) -> Turn {
    if MINE.with(|v| v.borrow().contains(&key)) {
        return Turn::Make(None);
    }
    let m = making();
    let mut keys = m.keys.lock().unwrap_or_else(|e| e.into_inner());
    if keys.contains_key(&key) {
        on_contention();
        let began = Instant::now();
        let most = Duration::from_millis(200);
        while keys.contains_key(&key) {
            let left = most.saturating_sub(began.elapsed());
            if left.is_zero() {
                break;
            }
            keys = m
                .done
                .wait_timeout(keys, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        if !keys.contains_key(&key) {
            return Turn::Waited;
        }
    }
    *keys.entry(key).or_insert(0) += 1;
    drop(keys);
    MINE.with(|v| v.borrow_mut().push(key));
    Turn::Make(Some(MakerGuard {
        key,
        _thread: std::marker::PhantomData,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_maker_deduplicates_and_avoids_self_deadlock() {
        let Turn::Make(guard) = acquire((0x1000, 0x2000, 0, false), || {}) else {
            panic!("first caller should make");
        };
        assert!(guard.is_some());
        // Nested call on the same thread proceeds immediately without deadlocking.
        let Turn::Make(nested) = acquire((0x1000, 0x2000, 0, false), || {}) else {
            panic!("nested same-thread call must not wait");
        };
        assert!(nested.is_none());
        // Another thread waits until `guard` drops, then gets `Turn::Waited`.
        let (tx, rx) = std::sync::mpsc::channel();
        let handle = std::thread::spawn(move || {
            matches!(
                acquire((0x1000, 0x2000, 0, false), || tx.send(()).unwrap()),
                Turn::Waited
            )
        });
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        drop(guard);
        assert!(
            handle.join().unwrap(),
            "second thread should observe Turn::Waited"
        );
    }
}
