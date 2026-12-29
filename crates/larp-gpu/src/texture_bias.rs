//! Render scale curves adapted from Larp More Better 0.9.0 sampler.rs.
//! Replace the negative secondary term only, never stack with a user offset.

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Bias {
    Auto,
    Nvidia,
    Nyquist,
    Soft,
    Fixed(f32),
}

fn parse(word: &str) -> Option<Bias> {
    let word = word.trim().to_ascii_lowercase();
    match word.as_str() {
        "auto" => Some(Bias::Auto),
        "nvidia" => Some(Bias::Nvidia),
        "nyquist" | "soft" => Some(Bias::Nyquist),
        "nvidia-soft" => Some(Bias::Soft),
        _ => word.parse::<f32>().ok().filter(|v| v.is_finite()).map(|v| Bias::Fixed(v.clamp(0.0, 2.0))),
    }
}

pub(crate) fn selected() -> Option<Bias> {
    static CHOICE: std::sync::OnceLock<Option<Bias>> = std::sync::OnceLock::new();
    *CHOICE.get_or_init(|| crate::startup::var("LARP_TEXTURE_BIAS").ok().as_deref().and_then(parse))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum AutoCurve {
    Nvidia,
    Nyquist,
    Rr,
    Sr,
    Other,
}


const DLSS_MIP_BIAS_EPSILON: f32 = 0.05;
const DLAA_SCALE: f32 = 0.99;
const FULL_BIAS_SCALE: f32 = 0.85;
const AUTO_BIAS_FLOOR: f32 = -1.0;
const SR_QUALITY_SCALE: f32 = 2.0 / 3.0;
const SR_PERFORMANCE_SCALE: f32 = 0.5;
const SR_ULTRA_PERFORMANCE_SCALE: f32 = 1.0 / 3.0;
const SR_QUALITY_SOFTENING: f32 = 0.385;
const SR_PERFORMANCE_SOFTENING: f32 = 0.475;
const SR_ULTRA_PERFORMANCE_SOFTENING: f32 = 0.7675;
const SHARPEST_BIAS: f32 = -3.0;

pub(crate) fn secondary(choice: Bias, scale: f32, authored: f32, dlss: bool, rr: bool) -> f32 {
    if !scale.is_finite() || scale <= 0.0 || authored >= 0.0 || !authored.is_finite() {
        return authored;
    }
    if !matches!(choice, Bias::Fixed(_)) && scale >= DLAA_SCALE {
        return (authored.max(-2.0) + 1.0).min(0.0);
    }
    let (curve, offset) = match choice {
        Bias::Fixed(value) => (AutoCurve::Nvidia, Some(value)),
        Bias::Nyquist => (AutoCurve::Nyquist, None),
        Bias::Nvidia => (AutoCurve::Nvidia, None),
        Bias::Auto | Bias::Soft if dlss && rr => (AutoCurve::Rr, None),
        Bias::Soft if dlss => (AutoCurve::Sr, None),
        Bias::Soft => (AutoCurve::Other, None),
        Bias::Auto => (AutoCurve::Nvidia, None),
    };
    let log2 = scale.log2();
    if let Some(offset) = offset {
        return ((log2 - 1.0).clamp(-2.0, 0.0) + offset).clamp(-3.0, 0.0);
    }
    if scale >= DLAA_SCALE {
        return 0.0;
    }
    let ramp = ((DLAA_SCALE - scale) / (DLAA_SCALE - FULL_BIAS_SCALE)).clamp(0.0, 1.0);
    let nyquist = log2.max(AUTO_BIAS_FLOOR);
    let nvidia = log2 - ramp * (1.0 - DLSS_MIP_BIAS_EPSILON);
    match curve {
        AutoCurve::Nyquist | AutoCurve::Rr => nyquist,
        AutoCurve::Nvidia => nvidia.max(SHARPEST_BIAS),
        AutoCurve::Other => (nvidia + sr_softening(scale)).max(SHARPEST_BIAS),
        AutoCurve::Sr if scale >= 0.75 => nyquist,
        AutoCurve::Sr => {
            // Above Quality, ease back to Nyquist by 3/4 scale. At high
            // render scales, extra detail on cutouts beats with the jitter
            // period. Keep the established lower-scale and manual curves.
            let sr = (nvidia + sr_softening(scale)).max(SHARPEST_BIAS);
            let blend = ((scale - SR_QUALITY_SCALE) / (0.75 - SR_QUALITY_SCALE)).clamp(0.0, 1.0);
            sr + (nyquist - sr) * blend
        }
    }
}

fn sr_softening(scale: f32) -> f32 {
    let between = |from: f32, to: f32| ((from - scale) / (from - to)).clamp(0.0, 1.0);
    SR_QUALITY_SOFTENING * between(DLAA_SCALE, SR_QUALITY_SCALE)
        + (SR_PERFORMANCE_SOFTENING - SR_QUALITY_SOFTENING) * between(SR_QUALITY_SCALE, SR_PERFORMANCE_SCALE)
        + (SR_ULTRA_PERFORMANCE_SOFTENING - SR_PERFORMANCE_SOFTENING)
            * between(SR_PERFORMANCE_SCALE, SR_ULTRA_PERFORMANCE_SCALE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_preserve_native_and_distinguish_rr_and_sr() {
        assert_eq!(parse("title"), None);
        assert_eq!(parse("NaN"), None);
        assert_eq!(parse(" soft "), Some(Bias::Nyquist));
        assert_eq!(secondary(Bias::Auto, 1.0, -1.5, true, true), -0.5);
        assert_eq!(secondary(Bias::Auto, 0.5, -1.0, true, true), -1.0);
        assert_eq!(secondary(Bias::Auto, 0.5, -1.0, true, false), -1.95);
        assert_eq!(secondary(Bias::Fixed(0.25), 0.5, -1.0, false, false), -1.75);
        assert_eq!(secondary(Bias::Soft, 0.75, -1.0, true, false), 0.75f32.log2());
        assert_eq!(secondary(Bias::Auto, f32::NAN, -0.5, true, true), -0.5);
    }
}
