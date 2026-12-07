use super::{
    SmallRanges, WcKind, classify_write_combined, subtract_sorted_parts_into,
    title_memory_is_write_combined, title_memory_write_combined, wc_subrange_enabled,
    write_combined_freed, write_combined_parts,
};

const MIB: u64 = 1 << 20;

/// Forgets what a test registered, whether it passes or not.
struct Cleanup(u64, u64);
impl Drop for Cleanup {
    fn drop(&mut self) {
        write_combined_freed(self.0 as usize, self.1 as usize);
    }
}

/// The pieces a range is cut into, honoring the per-region floor, merging
/// overlapping regions and the 4-entry inline list spilling to the heap.
#[test]
fn write_combined_parts_clip_merge_and_floor() {
    let base = 0x7d00_0000_0000u64;
    let _guard = Cleanup(base, 0x100_0000);
    // Two 512 KiB regions: under a 1 MiB floor, though adjacent.
    title_memory_write_combined(base as usize, (MIB / 2) as usize);
    title_memory_write_combined((base + MIB / 2) as usize, (MIB / 2) as usize);
    // Two overlapping 2 MiB regions: one part.
    title_memory_write_combined((base + 2 * MIB) as usize, (2 * MIB) as usize);
    title_memory_write_combined((base + 3 * MIB) as usize, (2 * MIB) as usize);
    assert_eq!(
        write_combined_parts(base, base + 6 * MIB, MIB).as_slice(),
        [(base + 2 * MIB, base + 5 * MIB)]
    );
    assert_eq!(
        write_combined_parts(base + MIB / 2, base + 4 * MIB + MIB / 2, 0).as_slice(),
        [
            (base + MIB / 2, base + MIB),
            (base + 2 * MIB, base + 4 * MIB + MIB / 2)
        ]
    );
    // Five holes cut a range into six pieces: past the inline four.
    let far = 0x7a00_0000_0000u64;
    let _far = Cleanup(far, 0x100_0000);
    for hole in 0..5 {
        title_memory_write_combined((far + (1 + 2 * hole) * MIB) as usize, MIB as usize);
    }
    let wc = write_combined_parts(far, far + 12 * MIB, MIB);
    let mut kept = SmallRanges::new();
    subtract_sorted_parts_into(far, far + 12 * MIB, wc.as_slice(), &mut kept);
    assert_eq!(wc.as_slice().len(), 5);
    assert_eq!(
        kept.as_slice(),
        [
            (far, far + MIB),
            (far + 2 * MIB, far + 3 * MIB),
            (far + 4 * MIB, far + 5 * MIB),
            (far + 6 * MIB, far + 7 * MIB),
            (far + 8 * MIB, far + 9 * MIB),
            (far + 10 * MIB, far + 12 * MIB),
        ]
    );
}

/// A copy over the title's 32-bit graphics heap, after its first 11 MiB:
/// 27 MiB write-combined read-only, 47 MiB write-combined writable,
/// 100 MiB cached. Partial, not whole; a copy inside the writable part
/// is whole.
#[test]
fn classifies_none_whole_and_partial() {
    let base = 0x7c00_0000_0000u64;
    let _guard = Cleanup(base, 200 * MIB);
    title_memory_write_combined((base + 11 * MIB) as usize, (27 * MIB) as usize);
    title_memory_write_combined((base + 38 * MIB) as usize, (47 * MIB) as usize);
    let (start, len) = (base + 11 * MIB, 174 * MIB);
    assert_eq!(classify_write_combined(start, len, MIB), WcKind::Partial);
    assert!(!title_memory_is_write_combined(
        start as usize,
        len as usize
    ));
    assert_eq!(
        classify_write_combined(base + 40 * MIB, MIB, MIB),
        WcKind::Whole
    );
    assert_eq!(
        classify_write_combined(base + 90 * MIB, 10 * MIB, MIB),
        WcKind::None
    );
    // Over a floor the regions do not reach: not partial.
    assert_eq!(classify_write_combined(start, len, 64 * MIB), WcKind::None);
    // Both write-combined parts cut out of the declared range leave the rest.
    let mut kept = SmallRanges::new();
    let wc = write_combined_parts(start, start + len, MIB);
    subtract_sorted_parts_into(start, start + len, wc.as_slice(), &mut kept);
    assert_eq!(kept.as_slice(), [(base + 85 * MIB, base + 185 * MIB)]);
    // Let go by allocation (length 0): the region found by its start.
    write_combined_freed((base + 38 * MIB) as usize, 0);
    assert_eq!(
        classify_write_combined(base + 40 * MIB, MIB, MIB),
        WcKind::None
    );
}

#[test]
fn switch_policy() {
    assert!(wc_subrange_enabled(false, false, true));
    assert!(
        !wc_subrange_enabled(false, false, false),
        "DEKUBI_WC_SUBRANGE_NO_BACK=0"
    );
    assert!(
        !wc_subrange_enabled(true, false, true),
        "DEKUBI_WC_NO_BACK=0 turns it off too"
    );
    assert!(
        !wc_subrange_enabled(false, true, true),
        "not with hardware ray tracing"
    );
}
