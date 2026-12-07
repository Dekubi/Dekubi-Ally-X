use super::{WINDOW, stream_len};

/// A stream reaches to the next texture, 64 KiB at least and never past its cell; with no
/// texture there it is an ask without a length.
#[test]
fn a_stream_reaches_to_the_next_texture() {
    let at = 5 * WINDOW + 0x3000;
    let limit = 6 * WINDOW;
    let next = |n: Option<u64>| {
        move |a: u64, l: u64| {
            assert_eq!((a, l), (at, limit));
            n
        }
    };
    assert_eq!(stream_len(at, next(Some(at + 0x2_0000))), Some(0x2_0000));
    assert_eq!(
        stream_len(at, next(Some(at + 0x100))),
        Some(64 << 10),
        "64 KiB at least"
    );
    assert_eq!(stream_len(at, next(None)), None);
    let near = 6 * WINDOW - 0x1000;
    assert_eq!(
        stream_len(near, |_, l| Some(l - 0x800)),
        Some(0x1000),
        "not past the cell"
    );
}
