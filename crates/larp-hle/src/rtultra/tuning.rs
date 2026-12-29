//! Opt-in live denoiser settings from Larp More Better. Only the verified
//! title callbacks write these globals. An F10 change publishes a request.

use std::sync::atomic::{AtomicU32, Ordering::{Acquire, Release}};

use super::{Q2, checked_span, read, write};

const SR_MIN_ALPHA2: usize = 0x06B4_DF00;
const SR_CAP1: usize = 0x06B4_DF18;
const SR_CAP2: usize = 0x06B4_DF1C;
const SR_DENOISE: usize = 0x06B4_DF28;

const SR_MIN_BLEND: usize = 0x06B4_DF40;

const SR_RAMP: usize = 0x06B4_DF48;
const SR_TRACE4: usize = 0x06B4_E010;
const SR_SPATIAL: usize = 0x06B4_E030;
// RT global illumination.
const GI_SCREEN_WEIGHT: usize = 0x06B4_DC94;
const GI_SCREEN_HYST: usize = 0x06B4_DC98;
const GI_HYST1: usize = 0x06B4_DD94;
const GI_HYST2: usize = 0x06B4_DD9C;
const GI_ITERS: usize = 0x06B4_DE20;
const GI_BATCH: usize = 0x06B4_DE24;
const GI_HYST3: usize = 0x06B4_DE28;
// RT local shadows.
const LS_BLEND: usize = 0x06B5_31DC;
const LS_BASE1: usize = 0x06B5_321C;
const LS_BASE2: usize = 0x06B5_3224;

const STOCK_MIN_ALPHA2: [f32; 2] = [0.025, 0.05];
const STOCK_TRACE4: [f32; 4] = [75.0, 150.0, 75.0, 75.0];
const STOCK_LS: [f32; 3] = [1.0, 0.25, 0.75];

#[derive(Clone, Copy, Debug, PartialEq)]
struct Tune {
    denoise: bool,
    spatial: i32,
    cap: i32,
    ramp: f32,
    min_blend: f32,
    min_alpha_scale: f32,
    trace_scale: f32,
    screen_hyst: f32,
    screen_weight: f32,
    hyst: [f32; 3],
    iters: i32,
    batch: u32,
    ls: [f32; 3],
}

/// 2.0 default: 2-pass reflection denoiser, 1.5x trace distance, stock GI temporal smoothing.
const CRISP: Tune = Tune {
    denoise: true,
    spatial: 2,
    cap: 2,
    ramp: 3.0,
    min_blend: 0.15,
    min_alpha_scale: 2.0,
    trace_scale: 1.5,
    screen_hyst: 0.995,
    screen_weight: 8.0,
    hyst: [0.995, 0.95, 0.95],
    iters: 1,
    batch: 12,
    ls: STOCK_LS,
};

/// 1.x aggressive tuning preset.
const MAX: Tune = Tune {
    denoise: true,
    spatial: 1,
    cap: 1,
    ramp: 2.0,
    min_blend: 0.25,
    min_alpha_scale: 3.0,
    trace_scale: 3.0,
    screen_hyst: 0.86,
    screen_weight: 3.5,
    hyst: [0.90, 0.82, 0.85],
    iters: 3,
    batch: 24,
    ls: [0.88, 0.35, 0.82],
};

/// 2.0 raw bypass: reflection denoisers disabled, 1 sample straight to upscaler/RR.
const RAW: Tune = Tune {
    denoise: false,
    spatial: 0,
    cap: 1,
    ramp: 1.5,
    min_blend: 0.30,
    min_alpha_scale: 4.0,
    trace_scale: 1.5,
    screen_hyst: 0.995,
    screen_weight: 8.0,
    hyst: [0.995, 0.95, 0.95],
    iters: 1,
    batch: 12,
    ls: STOCK_LS,
};

const NAMES: [&str; 5] = ["off", "crisp", "max", "raw", "auto"];

/// Parses `LARP_RT_ULTRA`: 0 off/stock/keep (default when unset), 1 crisp, 2 max, 3 raw/rr, 4 auto (Crisp).
pub fn parse_mode(value: Option<&str>) -> u32 {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        None | Some("") | Some("off" | "0" | "false" | "stock" | "keep") => 0,
        Some("auto") => 4,
        Some("crisp") => 1,
        Some("max") => 2,
        Some("raw" | "rr") => 3,
        Some(other) => {
            tracing::warn!("LARP_RT_ULTRA={other}: expected auto, crisp, max, raw, rr, stock, keep, or off; leaving off");
            0
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct TuningGlobals {
    denoise: u8,
    spatial: i32,
    cap1: i32,
    cap2: i32,
    ramp: f32,
    min_blend: f32,
    min_alpha2: [f32; 2],
    trace4: [f32; 4],
    screen_hyst: f32,
    screen_weight: f32,
    hyst: [f32; 3],
    iters: i32,
    batch: u32,
    ls: [f32; 3],
}

unsafe fn stock_mismatches(base: usize) -> Vec<&'static str> {
    let mut bad = Vec::new();
    let f = |rva| unsafe { read::<f32>(base, rva) };
    let i = |rva| unsafe { read::<i32>(base, rva) };
    let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
    if i(Q2 + 0x40) != 24 { bad.push("Q2 SSR steps") }
    if i(Q2 + 0xF0) != 16 { bad.push("Q2 probe atlas") }
    if !near(f(Q2 + 0x70), 0.5) || !near(f(Q2 + 0x74), 0.75) { bad.push("Q2 roughness") }
    if !near(f(SR_RAMP), 8.0) { bad.push("SR ramp") }
    if !near(f(SR_MIN_BLEND), 0.05) { bad.push("SR min blend") }
    if !near(f(SR_MIN_ALPHA2), 0.025) || !near(f(SR_MIN_ALPHA2 + 4), 0.05) { bad.push("SR min alpha") }
    if !near(f(SR_TRACE4), 75.0) || !near(f(SR_TRACE4 + 4), 150.0) { bad.push("SR trace distance") }
    if !near(f(GI_SCREEN_HYST), 0.995) || !near(f(GI_SCREEN_WEIGHT), 8.0) { bad.push("screen probes") }
    if !near(f(GI_HYST1), 0.995) || !near(f(GI_HYST2), 0.95) || !near(f(GI_HYST3), 0.95) { bad.push("radiance cache") }
    if i(GI_ITERS) != 1 || i(GI_BATCH) != 8 { bad.push("radiance cache rate") }
    if !near(f(LS_BLEND), 1.0) || !near(f(LS_BASE1), 0.25) || !near(f(LS_BASE2), 0.75) { bad.push("local shadows") }
    bad
}

fn tune_for_mode(m: u32) -> (u32, Tune) {
    match m {
        2 => (2, MAX),
        3 => (3, RAW),
        _ => (1, CRISP),
    }
}

fn active_tune(m: u32) -> Option<(u32, Tune)> {
    (m != 0).then(|| tune_for_mode(m))
}

unsafe fn read_stock_globals(base: usize) -> TuningGlobals {
    unsafe {
        TuningGlobals {
            denoise: read(base, SR_DENOISE),
            spatial: read(base, SR_SPATIAL),
            cap1: read(base, SR_CAP1),
            cap2: read(base, SR_CAP2),
            ramp: read(base, SR_RAMP),
            min_blend: read(base, SR_MIN_BLEND),
            min_alpha2: read(base, SR_MIN_ALPHA2),
            trace4: read(base, SR_TRACE4),
            screen_hyst: read(base, GI_SCREEN_HYST),
            screen_weight: read(base, GI_SCREEN_WEIGHT),
            hyst: [read(base, GI_HYST1), read(base, GI_HYST2), read(base, GI_HYST3)],
            iters: read(base, GI_ITERS),
            batch: read(base, GI_BATCH),
            ls: [read(base, LS_BLEND), read(base, LS_BASE1), read(base, LS_BASE2)],
        }
    }
}

unsafe fn apply_globals(base: usize, s: &TuningGlobals) {
    unsafe {
        write_reflections(base, s);
        write_gi(base, s);
    }
}

unsafe fn write_reflections(base: usize, s: &TuningGlobals) {
    unsafe {
        write(base, SR_DENOISE, s.denoise);
        write(base, SR_SPATIAL, s.spatial);
        write(base, SR_CAP1, s.cap1);
        write(base, SR_CAP2, s.cap2);
        write(base, SR_RAMP, s.ramp);
        write(base, SR_MIN_BLEND, s.min_blend);
        write(base, SR_MIN_ALPHA2, s.min_alpha2);
        write(base, SR_TRACE4, s.trace4);
    }
}

unsafe fn write_gi(base: usize, s: &TuningGlobals) {
    unsafe {
        write(base, GI_SCREEN_HYST, s.screen_hyst);
        write(base, GI_SCREEN_WEIGHT, s.screen_weight);
        write(base, GI_HYST1, s.hyst[0]);
        write(base, GI_HYST2, s.hyst[1]);
        write(base, GI_HYST3, s.hyst[2]);
        write(base, GI_ITERS, s.iters);
        write(base, GI_BATCH, s.batch);
        write(base, LS_BLEND, s.ls[0]);
        write(base, LS_BASE1, s.ls[1]);
        write(base, LS_BASE2, s.ls[2]);
    }
}

fn preset(t: Tune) -> TuningGlobals {
    TuningGlobals {
        denoise: u8::from(t.denoise),
        spatial: if t.denoise { t.spatial } else { 0 },
        cap1: t.cap,
        cap2: t.cap,
        ramp: t.ramp,
        min_blend: t.min_blend,
        min_alpha2: STOCK_MIN_ALPHA2.map(|a| (a * t.min_alpha_scale).clamp(0.005, 0.5)),
        trace4: STOCK_TRACE4.map(|d| (d * t.trace_scale).clamp(50.0, 600.0)),
        screen_hyst: t.screen_hyst,
        screen_weight: t.screen_weight,
        hyst: t.hyst,
        iters: t.iters,
        batch: t.batch,
        ls: t.ls,
    }
}

static ASKED: AtomicU32 = AtomicU32::new(0);
static WRITTEN: AtomicU32 = AtomicU32::new(0);

pub(crate) fn ask(mode: u32) {
    ASKED.store(if mode <= 4 { mode } else { 0 }, Release);
}

pub(super) fn requested() -> bool {
    ASKED.load(Acquire) != 0
}

pub(crate) fn available() -> bool {
    super::ARMED.get().is_some_and(|a| a.tuning.is_some())
}

pub(crate) fn status() -> String {
    if !available() {
        return if requested() {
            "Preset unavailable. Requires a supported build and stock denoisers at startup.".into()
        } else {
            String::new()
        };
    }
    let active = WRITTEN.load(Acquire);
    if active != active_tune(ASKED.load(Acquire)).map_or(0, |(mode, _)| mode) {
        "Waiting for the next reflection update.".into()
    } else if active != 0 {
        format!("Last reflection update applied the {} preset.", NAMES[active as usize])
    } else {
        String::new()
    }
}

pub(super) struct Tuning(TuningGlobals);

impl Tuning {
    pub(super) unsafe fn capture(base: usize, size: usize) -> Option<Self> {
        if !requested() {
            return None;
        }
        if std::env::var("LARP_TITLE_DENOISERS")
            .is_ok_and(|v| v.trim() == "0" || v.trim().eq_ignore_ascii_case("reflections"))
            || !checked_span(base, size, Q2, SR_SPATIAL + 4 - Q2, true)
            || !checked_span(base, size, LS_BLEND, LS_BASE2 + 4 - LS_BLEND, true)
        {
            tracing::warn!("RT Ultra: denoiser override or unavailable globals");
            return None;
        }
        // SAFETY: both spans are writable and the supported image is stopped.
        let mismatches = unsafe { stock_mismatches(base) };
        if !mismatches.is_empty() {
            tracing::warn!(?mismatches, "RT Ultra: unexpected stock settings");
            return None;
        }
        let stock = unsafe { read_stock_globals(base) };
        if stock.denoise > 1 || !stock.trace4.iter().all(|v| v.is_finite())
            || [stock.cap1, stock.cap2, stock.spatial].iter().any(|v| !(0..=16).contains(v))
        {
            tracing::warn!("RT Ultra: unsupported denoiser controls");
            return None;
        }
        Some(Self(stock))
    }

    /// Called only by the owner of the reflection globals. The result gives
    /// the denoise state for Q3 and whether its caps need updating.
    pub(super) unsafe fn apply(&self, base: usize) -> (bool, bool) {
        let previous = WRITTEN.load(Acquire);
        let next = active_tune(ASKED.load(Acquire));
        let (mode, denoise) = if let Some((mode, tune)) = next {
            unsafe { apply_globals(base, &preset(tune)) };
            (mode, tune.denoise)
        } else {
            if previous != 0 {
                unsafe { apply_globals(base, &self.0) };
            }
            (0, true)
        };
        if mode != previous {
            WRITTEN.store(mode, Release);
        }
        (denoise, mode != previous)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_presets_keep_the_values_in_range() {
        for t in [CRISP, MAX, RAW] {
            assert!(t.ramp >= 1.0 && t.min_blend <= 0.5 && t.trace_scale <= 3.0);
            assert!(t.hyst.iter().all(|h| (0.5..1.0).contains(h)));
        }
        assert!(!RAW.denoise && RAW.spatial == 0);
        assert_eq!(CRISP.spatial, 2);
        assert_eq!(CRISP.trace_scale, 1.5);
        assert_eq!((CRISP.screen_hyst, CRISP.screen_weight), (0.995, 8.0));
        assert_eq!(CRISP.hyst, [0.995, 0.95, 0.95]);
        assert_eq!((RAW.screen_hyst, RAW.screen_weight), (0.995, 8.0));
        assert_eq!(RAW.hyst, [0.995, 0.95, 0.95]);
    }

    #[test]
    fn mode_selection_defaults_off_and_supports_all_modes() {
        assert_eq!(parse_mode(None), 0);
        assert_eq!(parse_mode(Some("")), 0);
        assert_eq!(parse_mode(Some("off")), 0);
        assert_eq!(parse_mode(Some("0")), 0);
        assert_eq!(parse_mode(Some("unknown")), 0);
        assert_eq!(parse_mode(Some("auto")), 4);
        assert_eq!(tune_for_mode(4), (1, CRISP));
        assert_eq!(parse_mode(Some("crisp")), 1);
        assert_eq!(parse_mode(Some("max")), 2);
        assert_eq!(tune_for_mode(2), (2, MAX));
        assert_eq!(parse_mode(Some("raw")), 3);
        assert_eq!(parse_mode(Some("rr")), 3);
        assert_eq!(tune_for_mode(3), (3, RAW));
    }

    #[test]
    fn presets_cover_both_caps_the_atlas_filters_and_local_shadows() {
        let raw = preset(RAW);
        assert_eq!((raw.denoise, raw.spatial, raw.cap1, raw.cap2), (0, 0, 1, 1));
        let crisp = preset(CRISP);
        assert_eq!(crisp.min_alpha2, [0.05, 0.10]);
        assert_eq!(crisp.trace4, [112.5, 225.0, 112.5, 112.5]);
        assert_eq!(crisp.ls, STOCK_LS);
        assert_eq!(preset(MAX).ls, [0.88, 0.35, 0.82]);
        assert_eq!(active_tune(0), None);
    }
}
