use super::{RETIRED, Retired, RetirementQueue, bury, bury_lag};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

struct Flag(Arc<AtomicBool>);
impl Drop for Flag {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

#[test]
fn retirement_queue_releases_up_to_the_threshold_by_number_then_arrival() {
    let mut retired = RetirementQueue::new();
    let mut done = Vec::new();
    retired.select_ready(0, &mut done);
    for entry in [
        (120, 'a'),
        (100, 'b'),
        (140, 'c'),
        (110, 'd'),
        (130, 'e'),
        (110, 'f'),
    ] {
        retired.push_back(entry);
    }
    retired.select_ready(99, &mut done);
    assert!(done.is_empty());
    retired.select_ready(110, &mut done);
    assert_eq!(done, vec![(100, 'b'), (110, 'd'), (110, 'f')]);
    done.clear();
    retired.select_ready(130, &mut done);
    assert_eq!(done, vec![(120, 'a'), (130, 'e')]);
    done.clear();
    retired.select_ready(200, &mut done);
    assert_eq!(done, vec![(140, 'c')]);
}

#[test]
fn bury_drops_retired_objects_asynchronously() {
    let dropped = Arc::new(AtomicBool::new(false));
    RETIRED[0]
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push_back((0, Retired::Any(Box::new(Flag(dropped.clone())))));
    bury(bury_lag());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while !dropped.load(Ordering::Acquire) {
        assert!(
            std::time::Instant::now() < deadline,
            "retired object was not dropped by bury"
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}
