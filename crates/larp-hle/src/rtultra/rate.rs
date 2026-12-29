//! Moonshot opaque reflection rate. Glass and water stay on their own
//! grids. Only the setup callback changes rows after startup.

use std::sync::atomic::{AtomicU8, Ordering::{Acquire, AcqRel, Release}};

use super::{ARMED, GI_TIER, HALF_RATE_ROWS, OPAQUE_GRID_SHIFT, Q3, SR_UPSCALE, matches_code, read, write};

const OPAQUE_CULL_REMAP: usize = 0x80;
const NEVER_CULL: [f32; 2] = [-1.0, -0.5];

const ALPHA_RESOLVE_PICK: usize = 0x004D_773E;
const WATER_RESOLVE_PICK: usize = 0x004D_75D3;
const FULL_GRID_TIER: u8 = 3;

const fn compare_global_byte(site: usize, global: usize, value: u8) -> [u8; 7] {
    let [a, b, c, d] = (global.wrapping_sub(site + 7) as i32).to_le_bytes();
    [0x80, 0x3D, a, b, c, d, value]
}

const SITES: [usize; 2] = [ALPHA_RESOLVE_PICK, WATER_RESOLVE_PICK];
const ROWS: [usize; 4] = [HALF_RATE_ROWS[0], HALF_RATE_ROWS[1], HALF_RATE_ROWS[2], Q3];
const HALF: u8 = 0;
const GRID: u8 = 1;
const FULL: u8 = 2;
const AUTO: u8 = 3;
static ASKED: AtomicU8 = AtomicU8::new(HALF);

pub fn parse_rate(text: &str) -> u8 {
    match text.trim().to_ascii_lowercase().as_str() {
        "grid" => GRID,
        "full" | "1" => FULL,
        "auto" | "default" => AUTO,
        _ => HALF,
    }
}

fn select(asked: u8, rr: bool) -> u8 {
    match asked {
        AUTO if rr => FULL,
        FULL | GRID => asked,
        _ => HALF,
    }
}

pub(crate) fn ask(value: u8) {
    ASKED.store(value, Release);
}

pub(super) fn requested() -> bool {
    ASKED.load(Acquire) != HALF
}

fn desired() -> u8 {
    select(ASKED.load(Acquire), larp_gpu::dlss::rr_selected())
}

fn active() -> Option<&'static Rate> {
    ARMED.get()?.rate.as_ref()
}

pub(crate) fn available() -> bool {
    active().is_some() && larp_gpu::dlss::live()
}

pub(crate) fn status() -> String {
    let Some(rate) = active() else {
        return if requested() {
            "Unavailable. Requires the stock reflection grid and verified reset hooks at startup.".into()
        } else {
            String::new()
        };
    };
    match rate.running.load(Acquire) {
        current if current != desired() => "Waiting for reflection setup.".into(),
        FULL => "Full opaque grid with culling disabled.".into(),
        GRID => "Full opaque grid with original culling.".into(),
        _ => "Original opaque grid and culling.".into(),
    }
}

/// Called by the render thread only when the title can take a reset. Limit
/// requests to one per transition, even if the reset skips reflection setup.
pub fn request_rate_reset() -> bool {
    active().is_some_and(|rate| rate.stage(desired()))
}

fn codes(site: usize) -> ([u8; 7], [u8; 7]) {
    (compare_global_byte(site, SR_UPSCALE, 0), compare_global_byte(site, GI_TIER, FULL_GRID_TIER))
}

fn redirect_pair(
    mut patch: impl FnMut(usize, &[u8], &[u8]) -> Result<(), larp_loader::DetourError>,
) -> Result<bool, String> {
    for (i, site) in SITES.into_iter().enumerate() {
        let (opaque, grid) = codes(site);
        if let Err(error) = patch(site, &opaque, &grid) {
            if matches!(error, larp_loader::DetourError::Stuck(_)) {
                return Err(format!("reflection resolve at {site:#x} could not be restored: {error}"));
            }
            for &earlier in SITES[..i].iter().rev() {
                let (old, new) = codes(earlier);
                patch(earlier, &new, &old).map_err(|e| format!("reflection resolve rollback at {earlier:#x}: {e}"))?;
            }
            tracing::warn!(%error, "RR full rate: leaving both resolves on the original path");
            return Ok(false);
        }
    }
    Ok(true)
}

pub(super) struct Rate {
    culls: [[f32; 2]; 4],
    running: AtomicU8,
    staged: AtomicU8,
}

impl Rate {
    fn new(culls: [[f32; 2]; 4]) -> Self {
        Self { culls, running: AtomicU8::new(HALF), staged: AtomicU8::new(HALF) }
    }

    pub(super) unsafe fn capture(base: usize, size: usize) -> Option<Self> {
        if !requested() {
            return None;
        }
        let culls = ROWS.map(|row| unsafe { read::<[f32; 2]>(base, row + OPAQUE_CULL_REMAP) });
        if culls != [[0.5, 1.0], [0.75, 1.0], [0.0, 0.25], [0.75, 1.0]]
            || !SITES.into_iter().all(|site| matches_code(base, size, site, &codes(site).0))
        {
            tracing::warn!("RR full rate: unexpected retail culling ranges or resolve instructions");
            return None;
        }
        Some(Self::new(culls))
    }

    pub(super) unsafe fn redirect(&self, base: usize) -> Result<bool, String> {
        // SAFETY: both sites were compared on the exact image. The loader
        // checks again immediately before each change and before rollback.
        redirect_pair(|at, old, new| unsafe { larp_loader::patch(base + at, old, new) })
    }

    fn stage(&self, want: u8) -> bool {
        self.staged.swap(want, AcqRel) != want && want != self.running.load(Acquire)
    }

    fn row(&self, i: usize, next: u8) -> (u32, [f32; 2]) {
        let half = i < HALF_RATE_ROWS.len() && next == HALF;
        (u32::from(half), if next == FULL { NEVER_CULL } else { self.culls[i] })
    }

    pub(super) unsafe fn take(&self, base: usize) {
        let next = desired();
        for (i, row) in ROWS.into_iter().enumerate() {
            let (shift, cull) = self.row(i, next);
            // SAFETY: verified before title entry. Only the opaque grid is
            // ours. Do not write the adjacent glass and water shifts.
            unsafe {
                if row != Q3 {
                    write(base, row + OPAQUE_GRID_SHIFT, shift);
                }
                write(base, row + OPAQUE_CULL_REMAP, cull);
            }
        }
        self.running.store(next, Release);
        self.staged.store(next, Release);
    }

    pub(super) fn full_grid(&self) -> bool {
        self.running.load(Acquire) != HALF
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_rr_only_when_auto_is_explicit() {
        for (word, expected) in [("", HALF), ("off", HALF), ("0", HALF), ("half", HALF), ("on", HALF),
            (" GRID ", GRID), ("1", FULL), ("full", FULL)]
        {
            assert_eq!(select(parse_rate(word), false), expected);
            assert_eq!(select(parse_rate(word), true), expected);
        }
        assert_eq!(select(parse_rate("auto"), true), FULL);
        assert_eq!(select(parse_rate("auto"), false), HALF);
    }

    #[test]
    fn grid_keeps_culls_and_half_restores_each_row() {
        let culls = [[0.5, 1.0], [0.75, 1.0], [0.0, 0.25], [0.75, 1.0]];
        let rate = Rate::new(culls);
        assert!(rate.stage(FULL));
        assert!(!rate.stage(FULL));
        assert!(!rate.stage(HALF));
        assert!(rate.stage(GRID));
        for (i, cull) in culls.into_iter().enumerate() {
            assert_eq!(rate.row(i, FULL), (0, NEVER_CULL));
            assert_eq!(rate.row(i, GRID), (0, cull));
            assert_eq!(rate.row(i, HALF), (u32::from(i != 3), cull));
        }
    }

    #[test]
    fn second_site_failure_reverses_the_first_and_failed_rollback_stops_startup() {
        use larp_loader::DetourError::OtherCode;
        for rollback_fails in [false, true] {
            let mut calls = Vec::new();
            let result = redirect_pair(|site, old, new| {
                let (opaque, grid) = codes(site);
                if calls.len() == 2 {
                    assert_eq!(old, grid);
                    assert_eq!(new, opaque);
                } else {
                    assert_eq!(old, opaque);
                    assert_eq!(new, grid);
                }
                calls.push(site);
                if calls.len() == 2 || (calls.len() == 3 && rollback_fails) { Err(OtherCode(site)) } else { Ok(()) }
            });
            assert_eq!(calls, [SITES[0], SITES[1], SITES[0]]);
            assert_eq!(result.ok(), (!rollback_fails).then_some(false));
        }
    }
}
