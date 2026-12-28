//! Opt-in per-list weak copy memo adapted from Larp More Better's
//! descriptor/host.rs. Keep Dekubi's piece precedence, kept ranges and
//! fallible first uploads. Only the same fed mappings as Kept qualify.

use std::cell::{Cell, RefCell};
use std::sync::{Arc, OnceLock, Weak};

use super::{OPENED, Ordering, Shadow};

const SLOTS: usize = 64;

fn requested(value: &str) -> bool {
    matches!(value.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes")
}

thread_local! {
    static LIST: Cell<u64> = const { Cell::new(0) };
    static MEMO: RefCell<[Option<Entry<Shadow>>; SLOTS]> = const {
        RefCell::new([const { None }; SLOTS])
    };
}

pub(crate) struct Scope {
    previous: u64,
    // A guard must restore the list on the thread that entered it.
    _local: std::marker::PhantomData<std::rc::Rc<()>>,
}

impl Drop for Scope {
    fn drop(&mut self) {
        LIST.set(self.previous);
    }
}

fn enter(list: u64) -> Scope {
    Scope { previous: LIST.replace(list), _local: std::marker::PhantomData }
}

/// HostList gets a fresh number at creation and on each reset. A closed
/// list cannot hit outside bind, even if its storage is immediately reused.
pub(crate) fn bind(list: u64) -> Option<Scope> {
    static ON: OnceLock<bool> = OnceLock::new();
    let enabled = *ON.get_or_init(|| std::env::var("LARP_COPY_MEMO").is_ok_and(|v| requested(&v)));
    enabled.then(|| enter(list))
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Key {
    list: u64,
    opened: u64,
    seq: u64,
    frame: u64,
    address: u64,
    len: u64,
}

impl Key {
    fn new(list: u64, address: u64, len: u64) -> Self {
        Self {
            list,
            opened: OPENED.load(Ordering::Acquire),
            seq: crate::descriptor::stage::seq(),
            frame: crate::frame::current(),
            address,
            len,
        }
    }

    fn slot(self) -> usize {
        let a = self.address;
        ((a >> 4) ^ (a >> 12) ^ (a >> 20) ^ self.len) as usize & (SLOTS - 1)
    }
}

struct Entry<T> {
    key: Key,
    copy: Weak<T>,
}

impl<T> Entry<T> {
    fn hit(&self, key: Key, now: impl FnOnce() -> Key) -> Option<Arc<T>> {
        if key != self.key {
            return None;
        }
        let copy = self.copy.upgrade()?;
        (now() == key).then_some(copy)
    }
}

/// Called under the buffer table's read lock for an existing fed entry.
/// Never memoize misses, provisional copies or an object awaiting upload.
pub(super) fn remember(address: u64, len: u64, copy: &Arc<Shadow>) {
    let list = LIST.get();
    if list != 0 {
        let key = Key::new(list, address, len);
        MEMO.with_borrow_mut(|memo| memo[key.slot()] = Some(Entry { key, copy: Arc::downgrade(copy) }));
    }
}

/// Try only after pieces and the cheaper thread-local kept ranges.
pub(super) fn find(address: u64, len: u64) -> Option<Arc<Shadow>> {
    let list = LIST.get();
    if list == 0 {
        return None;
    }
    let key = Key::new(list, address, len);
    let copy = MEMO.with_borrow(|memo| {
        memo[key.slot()].as_ref()?.hit(key, || Key::new(list, address, len))
    })?;
    copy.used_again();
    Some(copy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_explicit_enable_words_open_a_nested_scope() {
        for value in ["0", "", "off", "bogus"] {
            assert!(!requested(value));
        }
        for value in ["1", "on", " Yes ", "TRUE"] {
            assert!(requested(value));
        }
        assert_eq!(LIST.get(), 0);
        {
            let _outer = enter(12);
            {
                let _inner = enter(27);
                assert_eq!(LIST.get(), 27);
            }
            assert_eq!(LIST.get(), 12);
        }
        assert_eq!(LIST.get(), 0);
    }

    #[test]
    fn exact_keys_do_not_pin_or_reuse_changed_mappings() {
        let key = Key { list: 1, opened: 2, seq: 3, frame: 4, address: 4096, len: 32 };
        let copy = Arc::new(42);
        let entry = Entry { key, copy: Arc::downgrade(&copy) };
        assert!(Arc::ptr_eq(&copy, &entry.hit(key, || key).unwrap()));
        for changed in [
            Key { list: 2, ..key },
            Key { opened: 3, ..key },
            Key { seq: 4, ..key },
            Key { frame: 5, ..key },
            Key { address: 4097, ..key },
            Key { len: 33, ..key },
        ] {
            assert!(entry.hit(changed, || changed).is_none());
            assert!(entry.hit(key, || changed).is_none());
        }
        assert_eq!(Arc::strong_count(&copy), 1);
        drop(copy);
        assert!(entry.hit(key, || key).is_none());
    }
}
