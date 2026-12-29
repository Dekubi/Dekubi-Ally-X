//! HDR tone mapping and grading before the interface, natively: the
//! replacements of the game's final composite (`PS_Composite`,
//! `shaders/replace-hdr/7c649c422f6208e4.pixel.hdr.hlsl`) and of its PQ
//! output's highlight shoulder (`6c948c6e56430fb7.pixel.hdr.hlsl`) read
//! their settings from the layer's constants, `b13 space50`, 16 dwords
//! ([`LAYER_CONSTANTS_REGISTER`]): what sov87/hdr-larp (GPL-3.0-or-later;
//! RenoDX's RenoDRT by clshortfuse, MIT) gives them through a ReShade
//! add-on, here a root parameter the layer adds to the pipelines of
//! replacements that bind it (`crate::pipeline::host`) and fills at each
//! draw (`crate::draw`).
//!
//! Off by default: only where HDR is on (`LARP_HDR=1`) and a tone mapper is
//! asked for at the start (`hdr_tonemap` in settings.ini, `LARP_HDR_TONEMAP`)
//! are the replacements read at all (`crate::shader_replace`,
//! `<hash>.pixel.hdr.dxil`, built from `shaders/replace-hdr`). It sits on top
//! of the layer's HDR10 output (`crate::hdr`): it changes only the game's own
//! scene before its HUD. While it is on, the post-present RenoDX pass
//! (`crate::renodx`) steps aside, so the picture is tone mapped once.
//!
//! The settings: `LARP_HDR_TONEMAP` (`off` default, `renodrt`, `aces`, `dice`,
//! `reinhard`, `game`: the game's own curve with the grading), `LARP_HDR_PEAK_NITS`
//! (0 or unset: the display's peak as Windows reports it, `LARP_HDR_MAX_NITS` where
//! set), and the grading (`LARP_HDR_EXPOSURE`, `_HIGHLIGHTS`, `_SHADOWS`, `_CONTRAST`,
//! `_SATURATION`, `_HIGHLIGHT_SATURATION`, `_BLOWOUT`, `_FLARE`, `_HUE_CORRECTION`,
//! `_GRADE_STRENGTH`, `_VIGNETTE`), and the scene's paper white `LARP_HDR_GAME_NITS`
//! (203; the HUD's is `LARP_HDR_PAPER_WHITE`). They change at any time ([`ask`], the
//! settings menu); the shaders read them at their next draw. Only where the game
//! draws in HDR do they do anything: the shaders test its HDR flag, and with the
//! flags dword 0 they are the game's own.
//!
//! Ported from DropItLikeItsHot's `larp-gpu/src/tonemap.rs` (GPL-3.0-or-later),
//! after sov87/hdr-larp f3fff1b (GPL-3.0-or-later) and RenoDX by clshortfuse (MIT).

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};

/// The register and space of the layer's constants in a replacement.
pub(crate) const LAYER_CONSTANTS_REGISTER: u32 = 13;
pub(crate) const LAYER_CONSTANTS_SPACE: u32 = 50;
/// Their size in dwords.
pub(crate) const LAYER_CONSTANTS_DWORDS: u32 = 16;
const N: usize = LAYER_CONSTANTS_DWORDS as usize;

/// The dwords, as the shaders' `RenoDXConfig` lays them out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Field {
    /// 0 the game's own curve, 1 RenoDRT, 2 ACES, 3 DICE, 4 Reinhard.
    ToneMapper = 0,
    PeakNits = 1,
    GameNits = 2,
    /// The view heap's slot for a list word with bit 31 set
    /// (`larp_shader::emit::heap_view_slot`, for either heap layout).
    HeapViewSlot = 3,
    Exposure = 4,
    Highlights = 5,
    Shadows = 6,
    Contrast = 7,
    Saturation = 8,
    HighlightSaturation = 9,
    Blowout = 10,
    Flare = 11,
    HueCorrection = 12,
    GradeStrength = 13,
    Vignette = 14,
    /// Above 0.5: on.
    Flags = 15,
}

static VALUES: [AtomicU32; N] = [const { AtomicU32::new(0) }; N];
/// The values the start gave (the variables'), for a setting put back to its default.
static DEFAULTS: [AtomicU32; N] = [const { AtomicU32::new(0) }; N];
// Larp More Better 0.8.1 / Moonshot: keep the brightness multiplier
// separate from the editable exposure and from the display peak.
static GAIN: AtomicU32 = AtomicU32::new(1.0f32.to_bits());
static START_GAIN: AtomicU32 = AtomicU32::new(1.0f32.to_bits());
static PEAK_GIVEN_AT_START: AtomicBool = AtomicBool::new(false);
/// The peak was given (not the display's).
static PEAK_GIVEN: AtomicBool = AtomicBool::new(false);
static STARTED: std::sync::Once = std::sync::Once::new();
/// The settings file asked for a tone mapper (not off) before [`wanted`] was read.
static FILE_ON: AtomicBool = AtomicBool::new(false);
/// Draws of replacements given the constants, since the start.
pub(crate) static DRAWS: AtomicU64 = AtomicU64::new(0);

fn env_f32(name: &str) -> Option<f32> {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse::<f32>().ok())
        .filter(|v| v.is_finite())
}

/// The tone mapper's number for a name (`game`, `renodrt`, `aces`, `dice`,
/// `reinhard`); `off` and unknown names: `None`.
pub fn tone_mapper_of(name: &str) -> Option<f32> {
    match name.trim().to_ascii_lowercase().as_str() {
        "vanilla" | "native" | "game" => Some(0.0),
        // (not `default`: the settings file's word for an option left at its default, here off)
        "renodrt" | "reference" => Some(1.0),
        "aces" => Some(2.0),
        "dice" | "neutral" => Some(3.0),
        "reinhard" => Some(4.0),
        _ => None,
    }
}

fn put(field: Field, value: f32) {
    VALUES[field as usize].store(value.to_bits(), Relaxed);
}

fn get(field: Field) -> f32 {
    f32::from_bits(VALUES[field as usize].load(Relaxed))
}

/// The settings from the variables, once (hdr-larp's "Reference (RenoDRT)"
/// preset where none is given).
fn start() {
    STARTED.call_once(|| {
        let gain = env_f32("LARP_HDR_BRIGHTNESS").unwrap_or(1.0).clamp(0.25, 4.0);
        START_GAIN.store(gain.to_bits(), Relaxed);
        GAIN.store(gain.to_bits(), Relaxed);
        let mapper = tone_mapper_of(&std::env::var("LARP_HDR_TONEMAP").unwrap_or_default());
        put(Field::ToneMapper, mapper.unwrap_or(1.0));
        let peak = env_f32("LARP_HDR_PEAK_NITS").filter(|&n| n > 0.0);
        PEAK_GIVEN.store(peak.is_some(), Relaxed);
        PEAK_GIVEN_AT_START.store(peak.is_some(), Relaxed);
        put(Field::PeakNits, peak.unwrap_or(1000.0).clamp(200.0, 4000.0));
        put(
            Field::GameNits,
            env_f32("LARP_HDR_GAME_NITS")
                .unwrap_or(203.0)
                .clamp(80.0, 500.0),
        );
        for (field, name, default, lo, hi) in [
            (Field::Exposure, "LARP_HDR_EXPOSURE", 1.0, 0.1, 4.0),
            (Field::Highlights, "LARP_HDR_HIGHLIGHTS", 1.0, 0.0, 2.0),
            (Field::Shadows, "LARP_HDR_SHADOWS", 1.0, 0.0, 2.0),
            (Field::Contrast, "LARP_HDR_CONTRAST", 1.0, 0.0, 2.0),
            (Field::Saturation, "LARP_HDR_SATURATION", 1.0, 0.0, 2.0),
            (
                Field::HighlightSaturation,
                "LARP_HDR_HIGHLIGHT_SATURATION",
                1.0,
                0.0,
                2.0,
            ),
            (Field::Blowout, "LARP_HDR_BLOWOUT", 0.0, 0.0, 1.0),
            (Field::Flare, "LARP_HDR_FLARE", 0.0, 0.0, 1.0),
            (
                Field::HueCorrection,
                "LARP_HDR_HUE_CORRECTION",
                0.5,
                0.0,
                1.0,
            ),
            (
                Field::GradeStrength,
                "LARP_HDR_GRADE_STRENGTH",
                1.0,
                0.0,
                1.0,
            ),
            (Field::Vignette, "LARP_HDR_VIGNETTE", 0.0, 0.0, 1.0),
        ] {
            put(field, env_f32(name).unwrap_or(default).clamp(lo, hi));
        }
        put(Field::Flags, if mapper.is_some() { 1.0 } else { 0.0 });
        for (d, v) in DEFAULTS.iter().zip(&VALUES) {
            d.store(v.load(Relaxed), Relaxed);
        }
        tracing::info!(
            on = mapper.is_some(),
            tone_mapper = get(Field::ToneMapper),
            peak_nits = peak.map_or_else(|| "the display's".to_owned(), |p| format!("{p}")),
            "HDR tone mapping before the interface (hdr-larp / RenoDX, native): settings"
        );
    });
}

/// Whether the run loads the tone mapping's replacements (`<hash>.<stage>.hdr.dxil`,
/// `crate::shader_replace`): HDR asked for (`LARP_HDR=1`) and a tone mapper asked for at the
/// start (`LARP_HDR_TONEMAP`, else settings.ini's `hdr_tonemap`). Read once, before any program
/// is translated; the settings change at any time after.
pub fn wanted() -> bool {
    static WANTED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *WANTED.get_or_init(|| {
        let asked = match std::env::var("LARP_HDR_TONEMAP") {
            Ok(v) => tone_mapper_of(&v).is_some(),
            Err(_) => FILE_ON.load(Relaxed),
        };
        // `display_info` is None unless Windows presents HDR10: an SDR desktop keeps the plain composite.
        let on = asked && crate::hdr::hdr_enabled() && crate::hdr::display_info().is_some();
        if asked {
            tracing::info!(
                on,
                "HDR tone mapping before the interface: asked for; on only with HDR (LARP_HDR=1 and Windows HDR on)"
            );
        }
        on
    })
}

/// Adjust brightness independently of the title's existing HDR brightness field.
pub fn ask_gain(value: Option<f64>) {
    start();
    let bits = value
        .filter(|v| v.is_finite())
        .map(|v| (v.clamp(0.25, 4.0) as f32).to_bits())
        .unwrap_or_else(|| START_GAIN.load(Relaxed));
    GAIN.store(bits, Relaxed);
}

fn apply_gain(values: &mut [u32; N], gain: f32) {
    if gain != 1.0 {
        let exposure = &mut values[Field::Exposure as usize];
        *exposure = (f32::from_bits(*exposure) * gain).clamp(0.05, 8.0).to_bits();
    }
}

/// The constants for a draw of a replacement that binds them.
pub(crate) fn constants() -> [u32; N] {
    start();
    static FIRST: std::sync::Once = std::sync::Once::new();
    FIRST.call_once(|| {
        tracing::info!(
            "HDR tone mapping: a replacement draws with the layer's constants (b13 space50)"
        )
    });
    let mut values = VALUES.each_ref().map(|v| v.load(Relaxed));
    apply_gain(&mut values, f32::from_bits(GAIN.load(Relaxed)));
    // The slot of the active heap layout (1,000,000 or 2,097,152 views); 0 lets the
    // shader use the one it was compiled for.
    values[Field::HeapViewSlot as usize] = if larp_shader::emit::view_title_limit() > 0 {
        larp_shader::emit::heap_view_slot()
    } else {
        0
    };
    // The display's peak as Windows reports it (with `LARP_HDR_MAX_NITS`), unless one was given.
    if !PEAK_GIVEN.load(Relaxed)
        && let Some([_, max, _]) = crate::hdr::display_info()
    {
        values[Field::PeakNits as usize] = max.clamp(200.0, 4000.0).to_bits();
    }
    values
}

/// The settings' `field` ([`Field`]'s number): `value`, or the start's where
/// `None`. The tone mapper's -1 is off (the game's picture).
pub fn ask(field: u8, value: Option<f64>) {
    start();
    let i = usize::from(field);
    if i >= N || i == Field::HeapViewSlot as usize {
        return;
    }
    if i == Field::ToneMapper as usize && value.is_some_and(|v| v >= 0.0) {
        FILE_ON.store(true, Relaxed);
    }
    let Some(v) = value.map(|v| v as f32).filter(|v| v.is_finite()) else {
        VALUES[i].store(DEFAULTS[i].load(Relaxed), Relaxed);
        if i == Field::ToneMapper as usize {
            VALUES[Field::Flags as usize]
                .store(DEFAULTS[Field::Flags as usize].load(Relaxed), Relaxed);
        }
        if i == Field::PeakNits as usize {
            PEAK_GIVEN.store(PEAK_GIVEN_AT_START.load(Relaxed), Relaxed);
        }
        return;
    };
    if i == Field::ToneMapper as usize {
        put(Field::Flags, if v < 0.0 { 0.0 } else { 1.0 });
        put(Field::ToneMapper, v.clamp(0.0, 4.0));
        return;
    }
    if i == Field::PeakNits as usize {
        PEAK_GIVEN.store(v > 0.0, Relaxed);
        if v > 0.0 {
            put(Field::PeakNits, v.clamp(200.0, 4000.0));
        }
        return;
    }
    VALUES[i].store(v.to_bits(), Relaxed);
}

/// For the settings menu: whether the tone mapping runs in this run, and with what.
pub fn status() -> String {
    if !wanted() {
        return "Not in this run: it needs HDR on and a tone mapper chosen at the start."
            .to_owned();
    }
    let values = constants();
    let peak = f32::from_bits(values[Field::PeakNits as usize]);
    let mapper = ["the game's curve", "RenoDRT", "ACES", "DICE", "Reinhard"]
        .get(get(Field::ToneMapper).round() as usize)
        .copied()
        .unwrap_or("?");
    if get(Field::Flags) < 0.5 {
        return "Off: the game's own picture.".to_owned();
    }
    if DRAWS.load(Relaxed) == 0 {
        return format!("{mapper} to {peak:.0} nits, waiting for the game's HDR picture.");
    }
    format!(
        "{mapper} to {peak:.0} nits, paper white {:.0}.",
        f32::from_bits(values[Field::GameNits as usize])
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brightness_changes_only_the_draw_exposure() {
        let mut base = [0; N];
        base[Field::Exposure as usize] = 2.5f32.to_bits();
        base[Field::PeakNits as usize] = 800.0f32.to_bits();
        for (gain, expected) in [(0.25, 0.625f32), (1.0, 2.5), (1.5, 3.75), (4.0, 8.0)] {
            let mut draw = base;
            apply_gain(&mut draw, gain);
            let mut wanted = base;
            wanted[Field::Exposure as usize] = expected.to_bits();
            assert_eq!(draw, wanted);
        }
    }

    #[test]
    fn sixteen_dwords_in_the_shaders_order() {
        assert_eq!(Field::Flags as usize + 1, LAYER_CONSTANTS_DWORDS as usize);
        assert_eq!(Field::HeapViewSlot as usize, 3);
        assert_eq!(Field::Vignette as usize, 14);
        assert_eq!(tone_mapper_of("RenoDRT"), Some(1.0));
        assert_eq!(tone_mapper_of(" game "), Some(0.0));
        assert_eq!(tone_mapper_of("off"), None);
        assert_eq!(tone_mapper_of("default"), None);
    }

    #[test]
    fn the_shaders_declare_the_sixteen_dwords_in_this_order() {
        for src in [
            include_str!("../../../shaders/replace-hdr/7c649c422f6208e4.pixel.hdr.hlsl"),
            include_str!("../../../shaders/replace-hdr/6c948c6e56430fb7.pixel.hdr.hlsl"),
        ] {
            let body = src
                .split("register(b13, space50)")
                .nth(1)
                .expect("the layer's constants");
            let body = &body[..body.find("};").expect("the cbuffer's end")];
            let names: Vec<&str> = body
                .lines()
                .filter_map(|l| l.split(';').next()?.split_whitespace().nth(1))
                .collect();
            assert_eq!(names.len(), LAYER_CONSTANTS_DWORDS as usize, "{names:?}");
            assert_eq!(names[Field::ToneMapper as usize], "rdx_tone_map_type");
            assert_eq!(names[Field::HeapViewSlot as usize], "rdx_heap_view_slot");
            assert_eq!(names[Field::Exposure as usize], "rdx_exposure");
            assert_eq!(names[Field::HighlightSaturation as usize], "rdx_highlight_saturation");
            assert_eq!(names[Field::Blowout as usize], "rdx_blowout");
            assert_eq!(names[Field::HueCorrection as usize], "rdx_hue_correction");
            assert_eq!(names[Field::GradeStrength as usize], "rdx_color_grade_strength");
            assert_eq!(names[Field::Flare as usize], "rdx_flare");
            assert_eq!(names[Field::Vignette as usize], "rdx_vignette_strength");
            assert_eq!(names[Field::Flags as usize], "rdx_flags");
            assert!(src.contains("#include \"view_heap_layout.hlsli\""));
        }
    }

    #[test]
    fn asking_off_clears_the_flag_and_the_heap_slot_is_not_settable() {
        ask(Field::ToneMapper as u8, Some(-1.0));
        assert_eq!(get(Field::Flags), 0.0);
        ask(Field::ToneMapper as u8, Some(9.0));
        assert_eq!((get(Field::Flags), get(Field::ToneMapper)), (1.0, 4.0));
        ask(Field::HeapViewSlot as u8, Some(5.0));
        ask(Field::PeakNits as u8, Some(50.0));
        assert_eq!(get(Field::PeakNits), 200.0);
        assert_ne!(
            VALUES[Field::HeapViewSlot as usize].load(Relaxed),
            5.0f32.to_bits()
        );
    }
}
