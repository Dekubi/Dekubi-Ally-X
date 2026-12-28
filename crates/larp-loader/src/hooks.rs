//! Per-build addresses in known title builds.
//!
//! Only per-build offsets live here (nothing of the title
//! itself). Every lookup checks the build's hash first.

/// First 16 hex digits of the BLAKE3 of the Series X 1.0.2.1 executable.
const BUILD_1_0_2_1: &str = "b99f876b74d4a77f";

/// The watchdog's heartbeat (title+0x71b6338): a time three of the title's
/// functions store there as it advances. The watchdog thread looks at it
/// once a second and ends the process when it has not changed for 30 looks
/// in a row, or when a section the title marked as GPU work has been open
/// for 300 s (the loop's first form only). The handler it calls decodes
/// "GPU Loc Sig" and writes 0x4d8bd421 to address 0: the kill the crash
/// reports show. Only the watchdog reads the heartbeat, and only to see
/// whether it changed, so a value written to it from outside counts as
/// the title advancing.
const HEARTBEAT: usize = 0x71b6338;

/// The address of the title's watchdog heartbeat ([`HEARTBEAT`]) in the
/// image at `base` whose original BLAKE3 is `hash`; `None` for another build.
pub fn watchdog_heartbeat(base: usize, hash: &blake3::Hash) -> Option<usize> {
    hash.to_hex()
        .starts_with(BUILD_1_0_2_1)
        .then_some(base + HEARTBEAT)
}

const FIXUP_MISS_TRAP: usize = 0x4da6315;
const FIXUP_MISS_TRAP_BYTES: [u8; 4] = [0xcc, 0x31, 0xc0, 0xc3];
const FIXUP_CALLER: usize = 0x4da62a0;
const FIXUP_CALLER_BYTES: [u8; 25] = [
    0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x48, 0x8b, 0x3a, 0x48, 0x85, 0xff, 0x74, 0x11, 0x48, 0x89, 0xd6, 0x48, 0x89,
    0xfa, 0xe8, 0x17, 0x00, 0x00, 0x00,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FixupSite {
    Found { trap: usize, caller_return: usize },
    OtherBuild,
    Moved,
}

pub(crate) fn fixup_miss_site(base: usize, hash: &blake3::Hash) -> FixupSite {
    if !hash.to_hex().starts_with(BUILD_1_0_2_1) {
        return FixupSite::OtherBuild;
    }
    let (trap, caller) = unsafe {
        (
            std::slice::from_raw_parts((base + FIXUP_MISS_TRAP) as *const u8, FIXUP_MISS_TRAP_BYTES.len()),
            std::slice::from_raw_parts((base + FIXUP_CALLER) as *const u8, FIXUP_CALLER_BYTES.len()),
        )
    };
    fixup_site_from(base, trap, caller)
}

fn fixup_site_from(base: usize, trap: &[u8], caller: &[u8]) -> FixupSite {
    if trap == FIXUP_MISS_TRAP_BYTES && caller == FIXUP_CALLER_BYTES {
        FixupSite::Found { trap: base + FIXUP_MISS_TRAP, caller_return: base + FIXUP_CALLER + FIXUP_CALLER_BYTES.len() }
    } else {
        FixupSite::Moved
    }
}

#[cfg(test)]
mod fixup_site_tests {
    use super::*;

    #[test]
    fn the_fixup_trap_is_armed_only_where_both_known_byte_runs_are_found() {
        let base = 0x1_4000_0000;
        assert_eq!(
            fixup_site_from(base, &FIXUP_MISS_TRAP_BYTES, &FIXUP_CALLER_BYTES),
            FixupSite::Found { trap: base + 0x4da6315, caller_return: base + 0x4da62b9 }
        );
        let mut trap = FIXUP_MISS_TRAP_BYTES;
        trap[3] = 0xc2;
        assert_eq!(fixup_site_from(base, &trap, &FIXUP_CALLER_BYTES), FixupSite::Moved);
        let mut caller = FIXUP_CALLER_BYTES;
        caller[21] = 0x18;
        assert_eq!(fixup_site_from(base, &FIXUP_MISS_TRAP_BYTES, &caller), FixupSite::Moved);
        assert_eq!(fixup_site_from(base, &FIXUP_MISS_TRAP_BYTES[..3], &FIXUP_CALLER_BYTES), FixupSite::Moved);
    }
}
