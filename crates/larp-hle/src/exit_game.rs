//! The pause menu's own Exit Game row, shown and made to end the title as its window's close button does (saves are
//! drained first). A console title has the row but shows it only on another platform, and its event goes nowhere here.
//! `LARP_EXIT_GAME=0` leaves the menu as the title has it. From Larp More Better 0.9.0 (`native_pause`,
//! `scriptevents`), for the image 1.0.2.1 only.

use std::sync::OnceLock;

use larp_loader::{LoadedImage, callhook};

/// The slot that holds the title's handler of a script event entering, that handler and how it begins.
const EVENT_SLOT: u32 = 0x062F_1010;
const ENTER: u32 = 0x027D_D320;
const ENTER_BYTES: [u8; 11] = [0x56, 0x57, 0x48, 0x83, 0xEC, 0x38, 0x48, 0x8D, 0x7C, 0x24, 0x20];
/// Where the event's hash is in the state the handler takes.
const HASH_AT: usize = 0x20;
/// Joaat of `exit_game`.
const EXIT_GAME: u32 = 0xF352_993A;

/// Where the pause menu, as it opens, passes whether the row shows (`mov edx, r14d`, `call EXIT_SETTER`).
const SHOW_ROW: u32 = 0x0235_6CC2;
const SHOW_ROW_BYTES: [u8; 8] = [0x44, 0x89, 0xF2, 0xE8, 0xB6, 0x66, 0x05, 0x00];
/// `mov dl, 1`, `nop`, the same call.
const ALWAYS_SHOW: [u8; 8] = [0xB2, 0x01, 0x90, 0xE8, 0xB6, 0x66, 0x05, 0x00];
const EXIT_SETTER: u32 = 0x023A_D380;
const EXIT_SETTER_BYTES: [u8; 15] =
    [0x48, 0x83, 0xC1, 0x0C, 0x41, 0xB8, 0xD2, 0x6A, 0xC4, 0x01, 0xE9, 0xB1, 0xFE, 0xFF, 0xFF];

type Enter = unsafe extern "system" fn(*mut u8);
static ORIGINAL: OnceLock<usize> = OnceLock::new();

fn wanted(asked: Option<&str>) -> bool {
    asked.is_none_or(|v| v.trim() != "0")
}

/// # Safety
/// `image` is mapped and none of its threads has started.
pub unsafe fn install(blake3_hex: &str, image: &LoadedImage) {
    if blake3_hex != larp_game::KNOWN_BUILDS[0].blake3 || !wanted(larp_gpu::startup::var("LARP_EXIT_GAME").ok().as_deref()) {
        return;
    }
    // SAFETY: the caller's promise.
    match unsafe { hook(image) } {
        Ok(()) => tracing::info!("pause menu: Exit Game ends the title (LARP_EXIT_GAME=0 leaves it to the title)"),
        Err(why) => tracing::warn!(why, "pause menu: Exit Game is left to the title"),
    }
}

/// Everything is checked before anything is written.
unsafe fn hook(image: &LoadedImage) -> Result<(), &'static str> {
    let code = |rva| image.code_address(rva).map_err(|_| "an address is not code");
    let (enter, row, setter) = (code(ENTER)?, code(SHOW_ROW)?, code(EXIT_SETTER)?);
    // SAFETY: code of the mapped image, read before the title runs.
    let same = unsafe {
        (enter as *const [u8; 11]).read() == ENTER_BYTES
            && (row as *const [u8; 8]).read() == SHOW_ROW_BYTES
            && (setter as *const [u8; 15]).read() == EXIT_SETTER_BYTES
    };
    if !same {
        return Err("the title's code is not as expected");
    }
    // SAFETY: a slot of the image; no title thread runs yet.
    if unsafe { image.read_pointer(EVENT_SLOT) }.ok() != Some(enter) {
        return Err("the script event slot holds something else");
    }
    if ORIGINAL.set(enter).is_err() {
        return Err("already installed");
    }
    // SAFETY: as above; `entered` has the handler's signature.
    unsafe { image.write_pointer(EVENT_SLOT, entered as *const () as usize) }.map_err(|_| "the slot was not written")?;
    // SAFETY: as above; the new bytes are whole instructions in the place of whole instructions.
    unsafe { callhook::patch_bytes(row, &SHOW_ROW_BYTES, &ALWAYS_SHOW) }.map_err(|_| "the row was not made to show")
}

unsafe extern "system" fn entered(state: *mut u8) {
    // SAFETY: the title's live event state.
    if unsafe { state.add(HASH_AT).cast::<u32>().read_unaligned() } == EXIT_GAME {
        crate::modules::lifecycle::end_title("Exit Game in the pause menu", Box::new(|| {}));
        return;
    }
    if let Some(&original) = ORIGINAL.get() {
        // SAFETY: the function the slot held, called as the title would.
        unsafe { std::mem::transmute::<usize, Enter>(original)(state) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_row_calls_the_same_setter_and_the_event_is_exit_game() {
        assert!(wanted(None) && wanted(Some("1")) && !wanted(Some(" 0 ")));
        assert_eq!(ALWAYS_SHOW[3..], SHOW_ROW_BYTES[3..]);
        let call = u32::from_le_bytes(SHOW_ROW_BYTES[4..].try_into().unwrap());
        assert_eq!(SHOW_ROW + 8 + call, EXIT_SETTER);
        let mut hash = 0u32;
        for b in b"exit_game" {
            hash = hash.wrapping_add(u32::from(*b));
            hash = hash.wrapping_add(hash << 10);
            hash ^= hash >> 6;
        }
        hash = hash.wrapping_add(hash << 3);
        hash ^= hash >> 11;
        assert_eq!(hash.wrapping_add(hash << 15), EXIT_GAME);
    }
}
