//! Dynamic FPS (`DEKUBI_DYNAMIC_FPS`), after Fritchii's built-in "Dynamic FPS
//! by Dark": the game's time follows real time at low frame rates instead of
//! slowing down.
//!
//! What the title does (game_scarlett_master.exe 1.0.2.1, image offsets; see
//! `frame_rate` for the rest of its timing): +0x2226040 makes each frame's
//! simulation step from the real time since the last frame, at least
//! `1 / rate` and at most 1/15 s. The upper bound is
//! `vmovss xmm3, [rip + disp]` at +0x2226045 (the float 1/15 at +0x6159ec0)
//! followed by `vminss`. So a frame longer than 66.7 ms still moves the game
//! only 66.7 ms: at 10 fps the game runs at two thirds of its speed.
//!
//! Here that one load is pointed at another constant the title already holds
//! (0.1 at +0x5fc7020, or 0.2 at +0x6159f8c), so game time stays real down to
//! 10 (or 5) frames a second. The shared 1/15 itself is left as it is. Every
//! byte read is compared first (the instruction, both constants); if anything
//! differs, nothing is written. No bytes of the title are kept here beyond the
//! eight of the instruction being checked.

/// The `vmovss xmm3, [rip + disp32]` that loads the longest step.
pub const STEP_LOAD: usize = 0x2226045;
/// Its bytes in 1.0.2.1 (the displacement reaches +0x6159ec0).
pub const STEP_LOAD_BYTES: [u8; 8] = [0xc5, 0xfa, 0x10, 0x1d, 0x73, 0x3e, 0xf3, 0x03];
/// The title's 1/15 s.
pub const FIFTEENTH: usize = 0x6159ec0;
/// The title's 0.1 and 0.2.
pub const TENTH: usize = 0x5fc7020;
pub const FIFTH: usize = 0x6159f8c;

/// The constant asked for: `None` for off. Unset, `on` or `10`: 0.1 s (real
/// speed down to 10 fps); `5`: 0.2 s; `0` or `off`: the title's 1/15 s.
pub fn longest_step(spec: Option<&str>) -> Option<(usize, f32)> {
    match spec.map(str::trim).unwrap_or("") {
        "" | "1" | "on" | "10" => Some((TENTH, 0.1)),
        "5" => Some((FIFTH, 0.2)),
        _ => None,
    }
}

/// The displacement that makes the load at `STEP_LOAD` read `target`.
pub fn displacement(target: usize) -> i32 {
    (target as i64 - (STEP_LOAD + STEP_LOAD_BYTES.len()) as i64) as i32
}

/// Points the step's upper bound at `target` (holding `value`) in the image
/// at `base` of `size` bytes.
///
/// # Safety
/// The image must be mapped and readable and none of its code running.
#[cfg(windows)]
pub unsafe fn apply(
    base: usize,
    size: usize,
    target: usize,
    value: f32,
) -> Result<(), &'static str> {
    use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
    use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    let inside = |at: usize, len: usize| at.checked_add(len).is_some_and(|end| end <= size);
    if !inside(STEP_LOAD, 8) || !inside(FIFTEENTH, 4) || !inside(target, 4) {
        return Err("outside the image");
    }
    // SAFETY: inside the mapped image (checked above), read only.
    let (code, old, new) = unsafe {
        (
            std::slice::from_raw_parts((base + STEP_LOAD) as *const u8, 8),
            std::ptr::read_unaligned((base + FIFTEENTH) as *const f32),
            std::ptr::read_unaligned((base + target) as *const f32),
        )
    };
    if code != STEP_LOAD_BYTES || old != 1.0f32 / 15.0 || new != value {
        return Err("not the title build it was made for");
    }
    let at = base + STEP_LOAD + 4;
    let mut protection = 0;
    // SAFETY: four bytes of the image's code, none of it running yet.
    unsafe {
        if VirtualProtect(at as *const _, 4, PAGE_EXECUTE_READWRITE, &mut protection) == 0 {
            return Err("Windows would not make it writable");
        }
        std::ptr::write_unaligned(at as *mut i32, displacement(target));
        FlushInstructionCache(GetCurrentProcess(), (base + STEP_LOAD) as *const _, 8);
        let mut was = 0;
        VirtualProtect(at as *const _, 4, protection, &mut was);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_checked_bytes_reach_the_fifteenth() {
        // The displacement in the title's instruction is the one to 1/15.
        let disp = i32::from_le_bytes(STEP_LOAD_BYTES[4..8].try_into().unwrap());
        assert_eq!(disp, displacement(FIFTEENTH));
    }

    #[test]
    fn the_switch_reads_as_documented() {
        assert_eq!(longest_step(None), Some((TENTH, 0.1)));
        assert_eq!(longest_step(Some("10")), Some((TENTH, 0.1)));
        assert_eq!(longest_step(Some(" 5 ")), Some((FIFTH, 0.2)));
        assert_eq!(longest_step(Some("off")), None);
        assert_eq!(longest_step(Some("0")), None);
    }
}
