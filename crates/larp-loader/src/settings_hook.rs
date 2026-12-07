//! The title's settings update calls code of ours first
//! (`DEKUBI_SETTINGS_HOOK`, on unless `0`), so the Cheats tab's waiting
//! clicks run on the game's update thread, which has the game's task queues,
//! even when the task-queue hook is off (`DEKUBI_MOD_DLL`, `queue_hook`).
//!
//! What the title does (`game_scarlett_master.exe` 1.0.2.1, image offsets):
//! the settings manager's update (+0xcab420, vtable slot +0x18) runs once per
//! frame on the title's update thread, from the game's system updates
//! (+0xcab240 / +0xcab0f0).
//!
//! The patch: its first two instructions (`push rsi ; sub rsp, 20h`, five
//! bytes) become a jump to a stub that calls the callback with the manager
//! (`rcx`), runs those instructions and jumps back. The first bytes are
//! compared first; another build is left alone and said so.
//!
//! Ported from ReVIctory `victory-loader/src/settings_hook.rs`
//! (GPL-3.0-or-later), hook only: the quality-level request is not ported.

use std::sync::OnceLock;

pub use crate::queue_hook::Patched;

/// The update's offset in the image.
pub const UPDATE_AT: usize = 0xca_b420;
/// `push rsi ; sub rsp, 20h`: the 5 bytes replaced.
pub const PROLOGUE: [u8; 5] = [0x56, 0x48, 0x83, 0xec, 0x20];
/// Its first bytes as compared: prologue, `cmp dword [rcx+840h], 0`, `mov rsi, rcx`.
pub const HEAD: [u8; 15] = [
    0x56, 0x48, 0x83, 0xec, 0x20, 0x83, 0xb9, 0x40, 0x08, 0x00, 0x00, 0x00, 0x48, 0x89, 0xce,
];

/// `rel32` from the end of an instruction at `end` to `to`.
fn rel(end: usize, to: usize) -> Option<[u8; 4]> {
    Some(i32::try_from(to as i64 - end as i64).ok()?.to_le_bytes())
}

/// The stub at `stub`: `push rcx ; sub rsp, 20h ; mov rax, callback ; call
/// rax ; add rsp, 20h ; pop rcx`, the prologue, `jmp` back behind it. (At
/// the update's entry the stack is 8 off 16; the push makes the call's
/// aligned. The update takes only `rcx`.)
fn stub(stub: usize, update: usize, callback: usize) -> Option<Vec<u8>> {
    let mut code = vec![0x51, 0x48, 0x83, 0xec, 0x20, 0x48, 0xb8];
    code.extend((callback as u64).to_le_bytes());
    code.extend([0xff, 0xd0, 0x48, 0x83, 0xc4, 0x20, 0x59]);
    code.extend(PROLOGUE);
    code.push(0xe9);
    let end = stub + code.len() + 4;
    code.extend(rel(end, update + PROLOGUE.len())?);
    Some(code)
}

/// Applies the patch to the image of `size` bytes at `base`, the update at
/// `at`: it calls `callback(manager)` first.
///
/// # Safety
/// The image stays mapped and no thread runs its code yet; `callback` is an
/// `extern "system" fn(*mut u8)` that lives as long as the image and does
/// not unwind.
#[cfg(windows)]
pub unsafe fn apply(base: usize, size: usize, at: usize, callback: usize) -> Patched {
    use crate::queue_hook::{matches, write_code};
    // SAFETY: as the caller says.
    match unsafe { matches(base, size, at, &HEAD) } {
        Err(why) => return Patched::Failed(why),
        Ok(false) => return Patched::Differs,
        Ok(true) => {}
    }
    let update = base + at;
    let Some(stub_at) = crate::queue_hook::near_code(update) else {
        return Patched::Failed("no room for code near the title's");
    };
    let (Some(code), Some(to_stub)) = (stub(stub_at, update, callback), rel(update + 5, stub_at))
    else {
        return Patched::Failed("out of reach");
    };
    let mut jump = vec![0xe9];
    jump.extend(to_stub);
    // SAFETY: our own fresh code memory, which nothing runs yet; then the
    // update's two whole instructions (compared above).
    unsafe {
        std::ptr::copy_nonoverlapping(code.as_ptr(), stub_at as *mut u8, code.len());
        if let Err(why) = write_code(update, &jump) {
            return Patched::Failed(why);
        }
    }
    Patched::Done
}

/// Whether it is asked for (`DEKUBI_SETTINGS_HOOK`, on unless `0`).
pub fn asked() -> bool {
    parse(std::env::var_os("DEKUBI_SETTINGS_HOOK").as_deref())
}

/// [`asked`]'s parse: on unless the value is exactly `0`.
pub fn parse(v: Option<&std::ffi::OsStr>) -> bool {
    v.is_none_or(|v| v != "0")
}

static STATE: OnceLock<Result<(), &'static str>> = OnceLock::new();

/// `None`: not asked for; else whether the update calls our code (or why not).
pub fn hooked() -> Option<Result<(), &'static str>> {
    STATE.get().copied()
}

/// Reads the switch and applies the patch if asked, logging the outcome.
///
/// # Safety
/// As [`apply`].
#[cfg(windows)]
pub unsafe fn apply_asked(base: usize, size: usize, callback: usize) {
    if !asked() {
        return;
    }
    // SAFETY: as the caller says.
    let done = unsafe { apply(base, size, UPDATE_AT, callback) };
    let site = format_args!("{UPDATE_AT:#x}");
    let state = match done {
        Patched::Done => {
            tracing::info!(%site, "title settings: settings update calls ours first; cheats run on the update thread (DEKUBI_SETTINGS_HOOK)");
            Ok(())
        }
        Patched::Differs => {
            tracing::warn!(%site, "title settings: not patched, bytes differ (another build?)");
            Err("the game's settings update is not the one expected (another build?)")
        }
        Patched::Failed(why) => {
            tracing::warn!(%site, why, "title settings: not patched");
            Err(why)
        }
    };
    let _ = STATE.set(state);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opt_out_parse() {
        use std::ffi::OsStr;
        assert!(parse(None));
        assert!(parse(Some(OsStr::new("1"))));
        assert!(parse(Some(OsStr::new(""))));
        assert!(!parse(Some(OsStr::new("0"))));
    }

    #[test]
    fn the_stub_calls_then_goes_on() {
        let code = stub(0x1000, 0x5000, 0x1122_3344_5566_7788).unwrap();
        assert_eq!(&code[..7], &[0x51, 0x48, 0x83, 0xec, 0x20, 0x48, 0xb8]);
        assert_eq!(
            u64::from_le_bytes(code[7..15].try_into().unwrap()),
            0x1122_3344_5566_7788
        );
        assert_eq!(&code[22..27], &PROLOGUE);
        let end = 0x1000 + code.len();
        assert_eq!(
            end as i64 + i64::from(i32::from_le_bytes(code[28..32].try_into().unwrap())),
            0x5005
        );
        assert!(HEAD.starts_with(&PROLOGUE));
    }

    #[cfg(windows)]
    #[test]
    fn the_patched_update_calls_ours_with_the_manager() {
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        use windows_sys::Win32::System::Memory::{
            MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc, VirtualFree,
        };
        static SEEN: AtomicUsize = AtomicUsize::new(0);
        extern "system" fn ours(manager: *mut u8) {
            // SAFETY: the test's manager.
            unsafe { manager.add(0x10).cast::<u32>().write(7) };
            SEEN.store(manager as usize, SeqCst);
        }
        // A fake update of the same head that returns [rcx+10h]:
        // HEAD ; mov eax, [rsi+10h] ; add rsp, 20h ; pop rsi ; ret.
        let mut update = HEAD.to_vec();
        update.extend([0x8b, 0x46, 0x10, 0x48, 0x83, 0xc4, 0x20, 0x5e, 0xc3]);
        // SAFETY: fresh memory of our own, written and run inside it.
        unsafe {
            let image = VirtualAlloc(
                std::ptr::null(),
                0x10000,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_EXECUTE_READWRITE,
            ) as *mut u8;
            assert!(!image.is_null());
            std::ptr::copy_nonoverlapping(update.as_ptr(), image.add(0x100), update.len());
            let manager = image.add(0x4000);
            let run: extern "system" fn(*mut u8) -> u32 = std::mem::transmute(image.add(0x100));
            assert_eq!(run(manager), 0);
            let callback: extern "system" fn(*mut u8) = ours;
            assert_eq!(
                apply(image as usize, 0x10000, 0x100, callback as usize),
                Patched::Done
            );
            assert_eq!(run(manager), 7, "ours ran first, the update after");
            assert_eq!(SEEN.load(SeqCst), manager as usize);
            assert_eq!(
                apply(image as usize, 0x10000, 0x100, callback as usize),
                Patched::Differs
            );
            VirtualFree(image.cast(), 0, MEM_RELEASE);
        }
    }
}
