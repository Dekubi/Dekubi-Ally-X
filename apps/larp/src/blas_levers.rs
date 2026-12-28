//! Opt-in: the title's dynamic BLAS compaction left off, and a log of its
//! first TLAS creates. Ported from Larp More Better 0.9.0.

use std::sync::atomic::{AtomicU32, Ordering};

/// Whether an opt-in `LARP_*` lever is on (`1`, `true` or `on`); unset or anything else is off.
fn parse_opt_in(value: Option<&str>) -> bool {
    value.map(str::trim).is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true") || v.eq_ignore_ascii_case("on"))
}

unsafe fn place_dyn_compaction(l: larp_game::hooks::Load, base: usize) -> Result<(), larp_loader::DetourError> {
    unsafe { larp_loader::patch(base + l.rva, l.old, l.new) }
}

/// `LARP_GUT_DYN_COMPACTION=1`: the title never turns on dynamic BLAS compaction, so its
/// dynamic bottom levels stop asking for compaction the layer rejects. Call before the title runs.
pub fn dyn_compaction(blake3_hex: &str, base: usize) {
    if !parse_opt_in(std::env::var("LARP_GUT_DYN_COMPACTION").ok().as_deref()) {
        return;
    }
    let Some(l) = larp_game::hooks::hooks(blake3_hex).and_then(|h| h.dyn_compaction) else {
        tracing::warn!("hook: none for this build (dynamic BLAS compaction gut)");
        return;
    };
    match unsafe { place_dyn_compaction(l, base) } {
        Ok(()) => tracing::info!("hook: dynamic BLAS compaction left off (title+{:#x})", l.rva + 13),
        Err(e) => tracing::warn!("hook: dynamic BLAS compaction gut at title+{:#x} not placed: {e}", l.rva),
    }
}

/// One title TLAS create seen by `LARP_TLAS_AUDIT=1`: its scene and partition, instance count and top flag bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TlasCreate {
    pub scene: Option<u32>,
    pub partition: Option<u32>,
    pub instances: u32,
    pub flags: u32,
}

const TLAS_AUDIT_CALLS: u32 = 128;
const TLAS_AUDIT_MAX_SCENES: u32 = 64;
static TLAS_AUDIT_AT: std::sync::OnceLock<(usize, larp_game::hooks::TlasAudit)> = std::sync::OnceLock::new();
static TLAS_AUDIT_SEEN: AtomicU32 = AtomicU32::new(0);

/// Decodes a TLAS create from its description word, its partition bit, and the scene whose partition lists are `lists`.
pub fn tlas_create(word: u32, partition_bit: u64, lists: u64, scenes: u32, scene_lists: impl Fn(u32) -> u64) -> TlasCreate {
    TlasCreate {
        scene: (0..scenes.min(TLAS_AUDIT_MAX_SCENES)).find(|&i| scene_lists(i) == lists),
        partition: (partition_bit != 0).then(|| partition_bit.trailing_zeros()),
        instances: word & 0x3FF_FFFF,
        flags: word >> 26,
    }
}

unsafe extern "C" fn tlas_audit_before(regs: *mut larp_loader::callhook::Regs) {
    let seen = TLAS_AUDIT_SEEN.fetch_add(1, Ordering::Relaxed);
    let Some(&(base, a)) = TLAS_AUDIT_AT.get().filter(|_| seen < TLAS_AUDIT_CALLS) else {
        return;
    };
    let create = unsafe {
        let regs = &*regs;
        let desc = regs.rcx as usize;
        let scenes = ((base + a.scene_count) as *const u32).read();
        tlas_create(
            ((desc + 0x10) as *const u32).read_unaligned(),
            ((desc + 0x18) as *const u64).read_unaligned(),
            regs.rdx,
            scenes,
            |i| ((base + a.scenes + i as usize * a.scene_stride + a.scene_partitions) as *const u64).read_unaligned(),
        )
    };
    tracing::info!(
        call = seen,
        scene = ?create.scene,
        partition = ?create.partition,
        instances = create.instances,
        flags = format_args!("{:#x}", create.flags),
        "TLAS audit: title TLAS create"
    );
}

/// `LARP_TLAS_AUDIT=1`: logs the title's first TLAS creates (scene, partition, instance count, flags). Call before the title runs.
pub fn tlas_audit(blake3_hex: &str, base: usize) {
    if !parse_opt_in(std::env::var("LARP_TLAS_AUDIT").ok().as_deref()) {
        return;
    }
    let Some(a) = larp_game::hooks::hooks(blake3_hex).and_then(|h| h.tlas_audit) else {
        tracing::warn!("hook: none for this build (TLAS audit)");
        return;
    };
    if TLAS_AUDIT_AT.set((base, a)).is_err() {
        return;
    }
    match unsafe { larp_loader::callhook::redirect_call(base + a.site, base + a.create, tlas_audit_before) } {
        Ok(()) => tracing::info!("hook: TLAS audit on the title's first {TLAS_AUDIT_CALLS} TLAS creates (title+{:#x})", a.site),
        Err(e) => tracing::warn!("hook: TLAS audit at title+{:#x} not placed: {e}", a.site),
    }
}

#[cfg(test)]
mod dyn_compaction_tests {
    use super::{parse_opt_in, place_dyn_compaction};

    const RETAIL_BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

    fn descriptor() -> larp_game::hooks::Load {
        larp_game::hooks::hooks(RETAIL_BUILD).and_then(|h| h.dyn_compaction).expect("1.0.2.1 dyn_compaction entry")
    }

    #[test]
    fn tlas_audit_decodes_the_titles_create_word() {
        let lists = [0x1000u64, 0x2000, 0x3000];
        let word = (2 << 26) | 0x1000_0000 | 4867;
        let create = super::tlas_create(word, 1 << 1, 0x2000, 3, |i| lists[i as usize]);
        assert_eq!(create, super::TlasCreate { scene: Some(1), partition: Some(1), instances: 4867, flags: 0b0110 });
        let unknown = super::tlas_create(0xC000_0001, 0, 0x4000, 3, |i| lists[i as usize]);
        assert_eq!(unknown, super::TlasCreate { scene: None, partition: None, instances: 1, flags: 0b11_0000 });
        let capped = super::tlas_create(1, 1, 0x9999, u32::MAX, |i| u64::from(i) + 0x9999 - 64);
        assert_eq!(capped.scene, None, "the scene search stops at the audit's bound");
    }

    #[test]
    fn opt_in_levers_are_off_unless_asked() {
        for off in [None, Some(""), Some("0"), Some("off"), Some("no")] {
            assert!(!parse_opt_in(off), "{off:?}");
        }
        for on in [Some("1"), Some(" 1 "), Some("true"), Some("ON")] {
            assert!(parse_opt_in(on), "{on:?}");
        }
    }

    #[test]
    fn dyn_compaction_gut_patches_the_retail_bytes() {
        let l = descriptor();
        let mut code = l.old.to_vec().into_boxed_slice();
        let base = (code.as_mut_ptr() as usize).wrapping_sub(l.rva);
        unsafe { place_dyn_compaction(l, base) }.expect("the retail bytes are patched");
        assert_eq!(&code[..], l.new);
    }

    #[test]
    fn dyn_compaction_gut_fails_closed_on_any_other_byte() {
        let l = descriptor();
        for at in [0, 8, 13, 18, l.old.len() - 1] {
            let mut code = l.old.to_vec().into_boxed_slice();
            code[at] ^= 0x01;
            let before = code.clone();
            let base = (code.as_mut_ptr() as usize).wrapping_sub(l.rva);
            let placed = unsafe { place_dyn_compaction(l, base) };
            assert!(matches!(placed, Err(larp_loader::DetourError::OtherCode(_))), "byte {at}: {placed:?}");
            assert_eq!(code, before, "byte {at}: a mismatched window is left as it was");
        }
    }
}
