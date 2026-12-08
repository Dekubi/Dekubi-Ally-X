//! The game's script interpreter calls code of ours first
//! (`DEKUBI_SCRIPT_HOOK`, on unless `0`), so that the overlay's Cheats tab
//! and Dekubi Online have a call-in every frame in the world, on the
//! script thread (the settings update, `settings_hook`, stops once the
//! world is in; the task-queue hook is off beside SunshineMenu).
//!
//! What the title does (game_scarlett_master.exe 1.0.2.1): `+0x3de2550`
//! runs one script thread (`rcx`; `cmp byte [rcx+10h], 1`), reached only
//! through a pointer. SunshineMenu patches the native call inside it
//! (`+0x3de7503`); this patch is at the entry, bytes it does not touch.
//!
//! The patch: the first three instructions (`push r15 ; push r14 ; push
//! r13`, six bytes) become a jump to a stub that saves the argument
//! registers, calls the callback, restores them, runs those instructions
//! and jumps back.

use crate::queue_hook::{Patched, matches, near_code, rel};
use std::sync::OnceLock;

/// The function's offset in the image.
pub const SCRIPT_AT: usize = 0x3de_2550;
/// `push r15 ; push r14 ; push r13`: the bytes replaced.
pub const PROLOGUE: [u8; 6] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55];
/// Its first bytes as compared: the pushes, then `sub rsp, 4d8h`.
pub const HEAD: [u8; 19] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xec,
    0xd8, 0x04, 0x00, 0x00,
];

/// The stub: `push rcx ; push rdx ; push r8 ; push r9 ; sub rsp, 28h ; mov
/// rax, callback ; call rax ; add rsp, 28h ; pop r9 ; pop r8 ; pop rdx ;
/// pop rcx`, the prologue, `jmp` back behind it. (At the entry the stack is
/// 8 off 16; four pushes and 28h make the call's aligned.)
fn stub(stub: usize, function: usize, callback: usize) -> Option<Vec<u8>> {
    let mut code = vec![0x51, 0x52, 0x41, 0x50, 0x41, 0x51, 0x48, 0x83, 0xec, 0x28, 0x48, 0xb8];
    code.extend((callback as u64).to_le_bytes());
    code.extend([0xff, 0xd0, 0x48, 0x83, 0xc4, 0x28, 0x41, 0x59, 0x41, 0x58, 0x5a, 0x59]);
    code.extend(PROLOGUE);
    code.push(0xe9);
    let end = stub + code.len() + 4;
    code.extend(rel(end, function + PROLOGUE.len())?);
    Some(code)
}

/// Applies the patch: the function at `base + SCRIPT_AT` calls `callback()` first.
///
/// # Safety
/// The image of `size` bytes at `base` stays mapped and no thread runs its
/// code yet; `callback` is an `extern "system" fn()` that lives as long as
/// the image and does not unwind.
#[cfg(windows)]
pub unsafe fn apply(base: usize, size: usize, callback: usize) -> Patched {
    // SAFETY: as the caller says.
    match unsafe { matches(base, size, SCRIPT_AT, &HEAD) } {
        Err(why) => return Patched::Failed(why),
        Ok(false) => return Patched::Differs,
        Ok(true) => {}
    }
    let function = base + SCRIPT_AT;
    let Some(stub_at) = near_code(function) else {
        return Patched::Failed("no room for code near the title's");
    };
    let (Some(code), Some(to_stub)) = (stub(stub_at, function, callback), rel(function + 5, stub_at)) else {
        return Patched::Failed("out of reach");
    };
    // The jump, then a `nop` over the sixth byte (the jump back lands behind it).
    let mut jump = vec![0xe9];
    jump.extend(to_stub);
    jump.push(0x90);
    // SAFETY: our own fresh code memory; then the function's three whole instructions (compared above).
    unsafe {
        std::ptr::copy_nonoverlapping(code.as_ptr(), stub_at as *mut u8, code.len());
        if let Err(why) = crate::queue_hook::write_code(function, &jump) {
            return Patched::Failed(why);
        }
    }
    Patched::Done
}

static STATE: OnceLock<Result<(), &'static str>> = OnceLock::new();

/// `None`: not asked for; else whether the interpreter calls our code (or why not).
pub fn hooked() -> Option<Result<(), &'static str>> {
    STATE.get().copied()
}

/// `DEKUBI_SCRIPT_HOOK`: on unless `0`.
pub fn asked() -> bool {
    std::env::var_os("DEKUBI_SCRIPT_HOOK").is_none_or(|v| v != "0")
}

/// Reads the switch and applies the patch if asked, saying what was done.
///
/// # Safety
/// As [`apply`].
#[cfg(windows)]
pub unsafe fn apply_asked(base: usize, size: usize, callback: usize) {
    if !asked() {
        return;
    }
    // SAFETY: as the caller says.
    let done = unsafe { apply(base, size, callback) };
    let site = format_args!("{SCRIPT_AT:#x}");
    let state = match done {
        Patched::Done => {
            tracing::info!(%site, "title scripts: the script interpreter calls ours first; the Cheats tab and Dekubi Online run on the script thread (DEKUBI_SCRIPT_HOOK)");
            Ok(())
        }
        Patched::Differs => {
            tracing::warn!(%site, "title scripts: not patched, the title's bytes there are not the ones expected (another build?)");
            Err("the game's script interpreter is not the one expected (another build?)")
        }
        Patched::Failed(why) => {
            tracing::warn!(%site, why, "title scripts: not patched");
            Err(why)
        }
    };
    let _ = STATE.set(state);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stub_restores_the_arguments_and_jumps_back_behind_the_prologue() {
        let (stub_at, function) = (0x1_0000_0000usize, 0x1_0010_0000usize);
        let code = stub(stub_at, function, 0x1122_3344_5566_7788).unwrap();
        assert!(code.starts_with(&[0x51, 0x52, 0x41, 0x50, 0x41, 0x51]));
        let tail = code.len() - 5 - PROLOGUE.len();
        assert_eq!(code[tail..tail + 6], PROLOGUE);
        let back = i32::from_le_bytes(code[code.len() - 4..].try_into().unwrap());
        assert_eq!((stub_at + code.len()) as i64 + back as i64, (function + 6) as i64);
        assert!(HEAD.starts_with(&PROLOGUE));
    }
}
