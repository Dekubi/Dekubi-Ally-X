//! Guarded retail lighting settings adapted from Larp More Better (Moonshot).
//! Dekubi already owns the reset detour and the second tile list. Reuse them.
//! Hooks remain inert until every prerequisite has succeeded before title entry.

pub(crate) mod rate;
pub use rate::{parse_rate, request_rate_reset};
mod tuning;

pub use tuning::parse_mode;
pub(crate) use tuning::{ask, available, status};

use std::sync::OnceLock;

use larp_loader::callhook::{Before, Regs, hook_entry};

// Retail build ray-tracing quality table (stride 0x100): High (Q2) and Ultra (Q3) rows.
const Q2: usize = 0x06B4_D960;
const Q3: usize = 0x06B4_DA60;
const Q3_PROBE_SPACING: usize = Q3;
const Q3_PROBE_MULT: usize = Q3 + 0x04;
const Q3_PROBE_SCALE: usize = Q3 + 0x0C;
const Q3_CAPS: [usize; 3] = [Q3 + 0x2C, Q3 + 0x30, Q3 + 0x38];
const Q3_ROUGH: [usize; 2] = [Q3 + 0x60, Q3 + 0x70];
const Q3_REMAP: [usize; 3] = [Q3 + 0x80, Q3 + 0x90, Q3 + 0xA0];
const LIVE_ROUGH: [usize; 3] = [0x06B4_DF70, 0x06B4_DF80, 0x06B4_DF90];
const LIVE_REMAP: [usize; 3] = [0x0876_E160, 0x0876_E170, 0x0876_E180];
const GI_TIER: usize = 0x06B4_DEF4;
const SR_UPSCALE: usize = 0x06B4_DF58;
const PROBE_CLAMP: usize = 0x06B4_DC88;
const STOCK_PROBE_CLAMP: i32 = 32;
const HALF_RATE_ROWS: [usize; 3] = [Q2 - 0x200, Q2 - 0x100, Q2];
const OPAQUE_GRID_SHIFT: usize = 0x20;
const PANE_GRID_SHIFTS: [usize; 2] = [0x24, 0x28];
const GRID_SHIFT_READS: [(usize, &[u8]); 5] = [
    (0x01EE_AA4A, &[0xE8, 0xC1, 0x73, 0x56, 0x03]),
    (0x0545_1E25, &[0x48, 0x8D, 0x05, 0x34, 0xB9, 0x6F, 0x01]),
    (0x01EE_AA56, &[0x44, 0x8A, 0x70, 0x20]),
    (0x01EE_AA5A, &[0x8A, 0x58, 0x24]),
    (0x01EE_AA5D, &[0x40, 0x8A, 0x78, 0x28]),
];

const SR_RESET: usize = 0x01EE_A9E0;
const SR_RESET_ENTRY: [u8; 7] = [0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55];

const SR_FRAME_UPDATE: usize = 0x0022_AEE0;
const SR_FRAME_UPDATE_ENTRY: [u8; 6] = [0x56, 0x53, 0x48, 0x83, 0xEC, 0x28];
const SR_DESTROY: usize = 0x0358_D170;
const SR_DESTROY_ENTRY: [u8; 16] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28,
];

const SAFE_ROUGH: [f32; 4] = [1.0, 2.0, 1.0, 1.0];
const SAFE_REMAP: [f32; 4] = [0.0, 0.25, 0.0, 0.0];

fn at<T: Copy>(base: usize, rva: usize) -> *mut T {
    (base + rva) as *mut T
}

/// # Safety
/// `base` is the mapped title image and `rva` points to writable data of type `T`.
unsafe fn read<T: Copy>(base: usize, rva: usize) -> T {
    unsafe { at::<T>(base, rva).read_volatile() }
}

/// # Safety
/// As [`read`].
unsafe fn write<T: Copy + PartialEq>(base: usize, rva: usize, v: T) {
    unsafe {
        if at::<T>(base, rva).read_volatile() != v {
            at::<T>(base, rva).write_volatile(v);
        }
    }
}

fn degenerate(v: [f32; 4]) -> bool {
    v.iter().any(|value| !value.is_finite()) || ((v[1] - v[0]).abs() < 1e-4 && v[0] > 0.5)
}

unsafe fn guard_q3(base: usize) -> u32 {
    let mut n = 0;
    unsafe {
        for (rvas, safe) in [
            (&Q3_ROUGH[..], SAFE_ROUGH),
            (&Q3_REMAP[..], SAFE_REMAP),
            (&LIVE_ROUGH[..], SAFE_ROUGH),
            (&LIVE_REMAP[..], SAFE_REMAP),
        ] {
            for &rva in rvas {
                if degenerate(read(base, rva)) {
                    write(base, rva, safe);
                    n += 1;
                }
            }
        }
    }
    n
}

const FIRST: usize = HALF_RATE_ROWS[0];
const END: usize = LIVE_ROUGH[2] + 16;
const PROBE_ATLAS: usize = Q3 + 0xF0;
const RETAIL: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

struct Armed {
    base: usize,
    gi: bool,
    tuning: Option<tuning::Tuning>,
    rate: Option<rate::Rate>,
}

static ARMED: OnceLock<Armed> = OnceLock::new();

fn gi_requested() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| larp_gpu::startup::var("LARP_RT_GI_ULTRA").is_ok_and(|v| v.trim() == "1"))
}

fn selected_gi(asked: bool, ready: bool, written: Option<f64>, title: Option<f64>) -> Option<f64> {
    if asked && ready {
        written.or(Some(3.0))
    } else if written.or(title).is_some_and(|v| v >= 3.0) {
        Some(2.0)
    } else {
        written
    }
}

pub(crate) fn gi_quality(written: Option<f64>, title: Option<f64>) -> Option<f64> {
    selected_gi(gi_requested(), ARMED.get().is_some_and(|a| a.gi), written, title)
}

fn checked_span(base: usize, size: usize, start: usize, len: usize, writable: bool) -> bool {
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE,
        PAGE_GUARD, PAGE_READONLY, PAGE_READWRITE, VirtualQuery,
    };
    let Some(end) = start.checked_add(len).filter(|&end| end <= size) else { return false };
    let Some(to) = base.checked_add(end) else { return false };
    let mut from = base + start;
    while from < to {
        // SAFETY: VirtualQuery only queries the mapping, with a full output record.
        let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        if unsafe { VirtualQuery(from as _, &mut info, size_of::<MEMORY_BASIC_INFORMATION>()) } == 0
            || info.State != MEM_COMMIT || info.Protect & PAGE_GUARD != 0
        {
            return false;
        }
        match info.Protect & 0xff {
            PAGE_READWRITE | PAGE_EXECUTE_READWRITE => {}
            PAGE_READONLY | PAGE_EXECUTE_READ if !writable => {}
            _ => return false,
        }
        let Some(next) = (info.BaseAddress as usize).checked_add(info.RegionSize) else { return false };
        if next <= from {
            return false;
        }
        from = next;
    }
    true
}

fn matches_code(base: usize, size: usize, site: usize, expected: &[u8]) -> bool {
    checked_span(base, size, site, expected.len(), false)
        // SAFETY: the caller owns the mapped image and title execution has not begun.
        && unsafe { std::slice::from_raw_parts((base + site) as *const u8, expected.len()) } == expected
}

fn stock_grid(row: impl Fn(usize) -> u32) -> bool {
    [OPAQUE_GRID_SHIFT, PANE_GRID_SHIFTS[0], PANE_GRID_SHIFTS[1]].into_iter().all(|shift| {
        HALF_RATE_ROWS.iter().all(|r| row(r + shift) == 1) && row(Q3 + shift) == 0
    })
}

fn stock_q3(word: impl Fn(usize) -> u32) -> bool {
    word(Q3_PROBE_SPACING) == 8 && word(Q3_PROBE_MULT) == 1
        && (f32::from_bits(word(Q3_PROBE_SCALE)) - 4.0).abs() < 1e-4
        && Q3_CAPS.into_iter().all(|rva| word(rva) == 16)
        && word(PROBE_ATLAS) == 32 && word(PROBE_CLAMP) == STOCK_PROBE_CLAMP as u32
        // The prepared-image range repair must still be visible in the loaded image.
        && Q3_REMAP.into_iter().all(|rva| {
            [0.75f32, 1.0, 0.75, 0.75].into_iter().enumerate()
                .all(|(i, v)| word(rva + 4 * i) == v.to_bits())
        })
}

unsafe fn write_q3(base: usize, denoise: bool) {
    // SAFETY: verified writable retail rows. Limit probe density and atlas size
    // together. The local final gathers have a fixed six-part dispatch capacity.
    unsafe {
        write(base, Q3_PROBE_SPACING, 32i32);
        write(base, Q3_PROBE_MULT, 4i32);
        write(base, Q3_PROBE_SCALE, 2.0f32);
        let caps = if denoise { [2i32; 3] } else { [1, 1, 0] };
        for (rva, cap) in Q3_CAPS.into_iter().zip(caps) {
            write(base, rva, cap);
        }
        write(base, PROBE_ATLAS, 16i32);
        write(base, PROBE_CLAMP, STOCK_PROBE_CLAMP);
    }
}

unsafe fn sync_upscale(a: &Armed) {
    let tier = unsafe { read::<i32>(a.base, GI_TIER) };
    let full = a.rate.as_ref().is_some_and(rate::Rate::full_grid);
    if full || (0..=3).contains(&tier) {
        unsafe { write(a.base, SR_UPSCALE, u8::from(!(full || a.gi && tier == 3))) };
    }
}

unsafe fn sync(a: &Armed, reset: bool) {
    // SAFETY: these locations were checked before publication. The title owns
    // this update boundary. No background thread edits its reflection table.
    unsafe {
        let (denoise, changed) = a.tuning.as_ref().map_or((true, false), |t| t.apply(a.base));
        if a.gi {
            if reset || changed {
                write_q3(a.base, denoise);
            }
            guard_q3(a.base);
        }
        if reset && let Some(rate) = &a.rate {
            rate.take(a.base);
        }
        if a.gi || a.rate.is_some() {
            sync_upscale(a);
        }
    }
}

/// # Safety
/// Only from the verified reflection setup hook, at the title reset boundary.
pub unsafe fn before_reset() {
    if let Some(a) = ARMED.get() {
        unsafe { sync(a, true) };
    }
}

unsafe extern "C" fn update(_: *mut Regs) {
    if let Some(a) = ARMED.get() {
        unsafe { sync(a, false) };
    }
}

pub fn owns_tiles() -> bool {
    ARMED.get().is_some_and(|a| a.gi || a.rate.is_some())
}

/// # Safety
/// The image with this original hash must be mapped at base for the title
/// lifetime. Run once after the setup and settings detours and before title
/// execution. The destroy callback must preserve the local tile owner.
pub unsafe fn install(
    hash: &str, base: usize, size: usize, setup: bool, settings: bool, destroy: Before,
) -> Result<(), String> {
    let gi = gi_requested();
    if !gi && !tuning::requested() && !rate::requested() {
        return Ok(());
    }
    let refuse = |why: &str| {
        tracing::warn!(why, "RT Ultra: request left inactive");
        Ok(())
    };
    if hash != RETAIL || base == 0 || !setup || !settings || ARMED.get().is_some() {
        return refuse("unknown build or missing settings or reflection setup hook");
    }
    if crate::beer::armed() || crate::settings::full_reflections() {
        return refuse("existing raw or full reflections own the grid");
    }
    let reset = larp_game::hooks::hooks(hash).and_then(|h| h.reflection_tiles);
    if !reset.is_some_and(|t| t.setup.rva == SR_RESET && t.setup.entry == SR_RESET_ENTRY
        && t.slots == [(0x0876_E680, 0x0876_E640), (0x0876_E6A0, 0x0876_E660)])
        || !GRID_SHIFT_READS.iter().all(|&(site, code)| matches_code(base, size, site, code))
        || !matches_code(base, size, SR_DESTROY, &SR_DESTROY_ENTRY)
        || !matches_code(base, size, SR_FRAME_UPDATE, &SR_FRAME_UPDATE_ENTRY)
        || !checked_span(base, size, FIRST, END - FIRST, true)
        || !checked_span(base, size, LIVE_REMAP[0], 0x30, true)
        || !checked_span(base, size, 0x0876_E640, 0x78, true)
    {
        return refuse("unrecognized reflection code or mapping");
    }
    // SAFETY: all accessed addresses are in the verified retail spans above.
    let word = |rva| unsafe { read::<u32>(base, rva) };
    if !stock_grid(word) || unsafe { read::<u8>(base, SR_UPSCALE) } != 1 {
        return refuse("unrecognized grid or upscale values");
    }
    let gi = gi && stock_q3(word);
    if gi_requested() && !gi {
        tracing::warn!("RT Ultra: unrecognized probes or ranges, keeping Ultra GI off");
    }
    let tuning = unsafe { tuning::Tuning::capture(base, size) };
    let mut rate = unsafe { rate::Rate::capture(base, size) };
    if !gi && tuning.is_none() && rate.is_none() {
        return Ok(());
    }
    // Hook callbacks cannot edit title state until ARMED is published.
    if let Err(error) = unsafe { hook_entry(base + SR_DESTROY, &SR_DESTROY_ENTRY, destroy) }
        .and_then(|_| unsafe { hook_entry(base + SR_FRAME_UPDATE, &SR_FRAME_UPDATE_ENTRY, update) })
    {
        tracing::warn!(%error, "RT Ultra: lifecycle hooks unavailable");
        return Ok(());
    }
    if let Some(rows) = &rate && !unsafe { rows.redirect(base)? } {
        rate = None;
    }
    let state = Armed { base, gi, tuning, rate };
    if gi {
        unsafe {
            write_q3(base, true);
            guard_q3(base);
        }
    }
    if let Some(rate) = &state.rate {
        unsafe { rate.take(base) };
    }
    if gi || state.rate.is_some() {
        unsafe { sync_upscale(&state) };
    }
    ARMED.set(state).map_err(|_| "a second RT Ultra installation was attempted".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ultra_needs_both_request_and_verified_guards_and_respects_lower_levels() {
        assert_eq!(selected_gi(false, true, Some(3.0), None), Some(2.0));
        assert_eq!(selected_gi(true, false, None, Some(3.0)), Some(2.0));
        assert_eq!(selected_gi(true, false, None, Some(1.0)), None);
        assert_eq!(selected_gi(true, true, None, Some(2.0)), Some(3.0));
        assert_eq!(selected_gi(true, true, Some(1.0), None), Some(1.0));
    }

    #[test]
    fn every_grid_shift_and_q3_guard_is_required() {
        let grid = |at| u32::from(at < Q3);
        assert!(stock_grid(grid));
        for rva in HALF_RATE_ROWS.into_iter().chain([Q3]) {
            for shift in [0x20, 0x24, 0x28] {
                assert!(!stock_grid(|at| grid(at) ^ u32::from(at == rva + shift)));
            }
        }
        let stock = |at: usize| match at {
            Q3_PROBE_SPACING => 8,
            Q3_PROBE_MULT => 1,
            Q3_PROBE_SCALE => 4f32.to_bits(),
            PROBE_CLAMP | PROBE_ATLAS => 32,
            _ if Q3_CAPS.contains(&at) => 16,
            _ => [0.75f32, 1.0, 0.75, 0.75][(at % 16) / 4].to_bits(),
        };
        assert!(stock_q3(stock));
        for site in Q3_CAPS.into_iter().chain([Q3_PROBE_SPACING, Q3_PROBE_MULT, Q3_PROBE_SCALE,
            PROBE_CLAMP, PROBE_ATLAS]).chain(Q3_REMAP)
        {
            assert!(!stock_q3(|at| if at == site { 0 } else { stock(at) }));
        }
    }
}
