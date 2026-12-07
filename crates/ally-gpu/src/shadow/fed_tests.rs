use super::*;

#[test]
fn untracked_when_in_place_or_fed() {
    // SAFETY: interface pointers nothing calls; the copies are never let go.
    let buffer = || unsafe { std::mem::transmute::<usize, ID3D12Resource>(8) };
    let heap = || unsafe {
        std::mem::transmute::<usize, windows::Win32::Graphics::Direct3D12::ID3D12Heap>(8)
    };
    for (placed, fed, untracked) in [
        (false, false, false),
        (false, true, true),
        (true, false, true),
        (true, true, true),
    ] {
        let mut copy = Shadow::new(buffer(), std::ptr::null_mut(), 0, 0x1000, 0x100);
        copy.fed = fed;
        if placed {
            copy.place = Some((heap(), 0));
        }
        assert_eq!(copy.untracked(), untracked, "placed {placed}, fed {fed}");
        assert_eq!(copy.in_place(), placed);
        std::mem::forget(copy);
    }
}
