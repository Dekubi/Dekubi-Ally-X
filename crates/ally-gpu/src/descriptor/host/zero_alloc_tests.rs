use super::*;

/// A dynamic slot (past the title's `count`, with no `Made` key) that
/// shows a host texture is still reported by `slots_showing`, not a
/// title slot a draw makes again: slot eviction then counts the texture
/// as blocked and leaves it, as before the key was carried.
#[test]
fn a_dynamic_slot_showing_a_texture_still_blocks_its_eviction() {
    use windows::core::Interface;

    let Some(h) = host() else {
        return; // no host GPU
    };
    let Some(heap) = HostHeap::new(false, 4) else {
        return;
    };
    let s0 = heap.dynamic(1).unwrap();
    assert!(s0 >= heap.count, "a dynamic slot lies past the title's");
    assert_eq!(heap.made.get(s0), None, "and has no Made key");
    let (buf, _) = h.upload_buffer(256).expect("upload buffer");
    let raw = buf.as_raw() as usize;
    heap.keep_ref(s0, Some(&buf));
    let found = heap.slots_showing(&std::collections::HashSet::from([raw]), 0, 0);
    assert_eq!(found.len(), 1, "the dynamic slot is reported");
    let (index, shown, key, ok, _, indexed) = found[0];
    assert_eq!((index, shown, key), (s0, raw, 0));
    assert!(
        !ok && !indexed,
        "neither made again by a draw nor picked by index: blocked"
    );
    heap.keep_ref(s0, None);
}

#[test]
fn keep_ref_skips_clone_on_identity_and_retires_on_replacement() {
    use windows::core::Interface;

    let Some(h) = host() else {
        return; // no host GPU
    };
    let Some(heap) = HostHeap::new(false, 4) else {
        return;
    };
    let s0 = heap.dynamic(1).unwrap();
    let (buf_a, _) = h.upload_buffer(256).expect("upload buffer A");
    let (buf_b, _) = h.upload_buffer(256).expect("upload buffer B");

    assert_eq!(crate::host::references(&buf_a), 1);
    assert_eq!(crate::host::references(&buf_b), 1);

    // First bind takes one COM reference into `kept[s0]`.
    heap.keep_ref(s0, Some(&buf_a));
    assert_eq!(crate::host::references(&buf_a), 2);
    assert_eq!(
        heap.kept_in(s0).as_ref().map(Interface::as_raw),
        Some(buf_a.as_raw())
    );
    #[cfg(feature = "diagnostics")]
    assert_eq!(heap.shows(s0, &buf_a), Some(true));

    // Repeated binds of the same COM resource short-circuit without cloning
    // or pushing duplicates into the retirement queue.
    for _ in 0..16 {
        heap.keep_ref(s0, Some(&buf_a));
    }
    assert_eq!(crate::host::references(&buf_a), 2);
    assert_eq!(
        heap.kept_in(s0).as_ref().map(Interface::as_raw),
        Some(buf_a.as_raw())
    );

    // Replacing with `buf_b` swaps the slot and retires `buf_a`.
    heap.keep_ref(s0, Some(&buf_b));
    assert_eq!(
        heap.kept_in(s0).as_ref().map(Interface::as_raw),
        Some(buf_b.as_raw())
    );
    assert_eq!(crate::host::references(&buf_b), 2);
    // `buf_a` is no longer held by the slot: refcount is 1 (dropped
    // immediately if bury_lag == 0) or 2 (local + retirement queue).
    assert!(matches!(crate::host::references(&buf_a), 1 | 2));
    #[cfg(feature = "diagnostics")]
    {
        assert_eq!(heap.shows(s0, &buf_b), Some(true));
        assert_eq!(heap.shows(s0, &buf_a), Some(false));
    }

    // Clearing to `None` retires `buf_b`; clearing again is a no-op.
    heap.keep_ref(s0, None);
    assert!(heap.kept_in(s0).is_none());
    heap.keep_ref(s0, None);
    assert!(heap.kept_in(s0).is_none());
    assert!(matches!(crate::host::references(&buf_b), 1 | 2));

    heap.release(heap.id(), s0, 1, true);
}
