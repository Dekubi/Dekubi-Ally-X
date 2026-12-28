//! `LARP_WC_KEEP=<MiB>` (2 to 256, 0 and unset: off; upstream: 64): freed
//! pages of the write-combined heap stay committed up to that much, the
//! longest freed given back first, so that a range freed and taken again
//! costs no decommit and no page faults. From Larp More Better 0.9.0.

use std::collections::BTreeMap;

pub(super) fn budget() -> usize {
    static BUDGET: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *BUDGET.get_or_init(|| parse(crate::startup::var("LARP_WC_KEEP").ok().as_deref()))
}

fn parse(value: Option<&str>) -> usize {
    let mib = value.and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0);
    if mib < 2 { 0 } else { mib.min(256) << 20 }
}

/// Free ranges still committed: start to end and age, and starts by age.
pub(super) struct Kept {
    ranges: BTreeMap<usize, (usize, u64)>,
    ages: BTreeMap<(u64, usize), ()>,
    bytes: usize,
    next: u64,
}

impl Kept {
    pub(super) const fn new() -> Self {
        Self { ranges: BTreeMap::new(), ages: BTreeMap::new(), bytes: 0, next: 0 }
    }

    fn insert(&mut self, from: usize, to: usize, age: u64) {
        self.ranges.insert(from, (to, age));
        self.ages.insert((age, from), ());
        self.bytes += to - from;
    }

    fn remove(&mut self, from: usize) -> Option<(usize, u64)> {
        let (to, age) = self.ranges.remove(&from)?;
        self.ages.remove(&(age, from));
        self.bytes -= to - from;
        Some((to, age))
    }

    /// `[from, to)` is in use again. What is kept either side stays.
    pub(super) fn take(&mut self, from: usize, to: usize) {
        while let Some((&start, &(end, _))) = self.ranges.range(..to).next_back() {
            if end <= from {
                break;
            }
            let Some((_, age)) = self.remove(start) else { break };
            if end > to {
                self.insert(to, end, age);
            }
            if start < from {
                self.insert(start, from, age);
            }
        }
    }

    /// `[from, to)` was freed: kept, and the oldest past `budget` handed to
    /// `decommit`.
    pub(super) fn keep(&mut self, from: usize, to: usize, budget: usize, mut decommit: impl FnMut(usize, usize)) {
        self.take(from, to);
        self.next += 1;
        self.insert(from, to, self.next);
        while self.bytes > budget
            && let Some((&(_, start), ())) = self.ages.first_key_value()
            && let Some((end, _)) = self.remove(start)
        {
            decommit(start, end - start);
        }
    }
}

#[test]
fn freed_pages_are_kept_to_the_budget_and_never_given_back_while_in_use() {
    assert_eq!([None, Some("0"), Some("1"), Some("16"), Some("999"), Some("x")].map(parse), [0, 0, 0, 16 << 20, 256 << 20, 0]);
    let mut kept = Kept::new();
    let mut gone = Vec::new();
    let mut keep = |kept: &mut Kept, from, to| kept.keep(from, to, 0x6000, |at, size| gone.push((at, size)));
    keep(&mut kept, 0x1000, 0x5000);
    keep(&mut kept, 0x8000, 0xa000);
    // The middle of the oldest is allocated again.
    kept.take(0x2000, 0x3000);
    assert_eq!(kept.bytes, 0x5000);
    keep(&mut kept, 0x10000, 0x12000);
    assert_eq!(kept.bytes, 0x6000);
    // An allocation across two kept ranges and the gap between them.
    kept.take(0x4000, 0x9000);
    assert_eq!(kept.bytes, 0x5000 - 0x1000);
    kept.take(0, usize::MAX);
    assert_eq!(kept.bytes, 0);
    assert!(kept.ages.is_empty());
    assert_eq!(gone, [(0x1000, 0x1000)], "the oldest, without what is in use");
}
