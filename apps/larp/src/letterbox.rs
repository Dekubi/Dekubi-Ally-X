//! Adapted from Larp More Better 0.9.0 Moonshot (GPL-3.0-or-later).
/// Aspect ratio threshold above 16:9 (~1.7955) to distinguish true ultrawide
/// outputs from 16:9 (1.7778) and 16:10 (1.6000) modes.
const ULTRAWIDE_ASPECT_MIN: f64 = (16.0 / 9.0) * 1.01;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Auto,
    Always,
    Off,
}

fn parse_one(value: Option<&str>) -> Option<Result<Mode, String>> {
    let raw = value?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(match trimmed.to_ascii_lowercase().as_str() {
        "auto" => Ok(Mode::Auto),
        "1" | "on" | "true" | "yes" | "always" => Ok(Mode::Always),
        "0" | "off" | "false" | "no" => Ok(Mode::Off),
        _ => Err(format!("unrecognised letterbox setting {raw:?}")),
    })
}

fn resolve_mode(primary: Option<&str>, alias: Option<&str>) -> Result<Mode, String> {
    if let Some(res) = parse_one(primary) {
        return res;
    }
    if let Some(res) = parse_one(alias) {
        return res;
    }
    Ok(Mode::Auto)
}

fn is_ultrawide_aspect(width: u32, height: u32) -> bool {
    height > 0 && (f64::from(width) / f64::from(height)) > ULTRAWIDE_ASPECT_MIN
}

fn should_apply(mode: Mode, output_resolution: Option<(u32, u32)>) -> bool {
    match mode {
        Mode::Always => true,
        Mode::Off => false,
        Mode::Auto => output_resolution.is_some_and(|(w, h)| is_ultrawide_aspect(w, h)),
    }
}

// Keep Dekubi's existing launcher checkbox authoritative when both keys
// are absent. Explicit auto uses the output size, never the render scale.
pub(super) fn requested() -> bool {
    let primary = std::env::var("LARP_NO_LETTERBOX").ok();
    let alias = std::env::var("LARP_ULTRAWIDE_LETTERBOX").ok();
    if primary.is_none() && alias.is_none() {
        return false;
    }
    let mode = match resolve_mode(primary.as_deref(), alias.as_deref()) {
        Ok(mode) => mode,
        Err(error) => {
            tracing::warn!(%error);
            return false;
        }
    };
    let output = std::env::var("LARP_RESOLUTION").ok()
        .and_then(|s| larp_game::settings::output_choice(&s));
    should_apply(mode, output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_and_aspect() {
        assert_eq!(resolve_mode(Some("0"), Some("1")), Ok(Mode::Off));
        assert_eq!(resolve_mode(None, Some("yes")), Ok(Mode::Always));
        assert!(resolve_mode(Some("bad"), Some("1")).is_err());
        assert!(!should_apply(Mode::Auto, None));
        assert!(!should_apply(Mode::Auto, Some((1920, 1080))));
        assert!(should_apply(Mode::Auto, Some((3440, 1440))));
        assert!(!should_apply(Mode::Auto, Some((3440, 0))));
    }
}
