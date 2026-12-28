//! Apply the launcher's shared overlay settings to the in-game display.

use super::{Setting, layer_default};
use larp_gpu::overlay::{self, PanelPosition};

/// Only in the absence of the current name. Keep the shared overlay's
/// readability floor and report the effective value.
pub(super) fn legacy_override(def: &Setting, read: impl FnOnce(&str) -> Option<String>) -> Option<(String, f64)> {
    match def.key {
        "panel_position" => {
            let raw = read("LARP_PANEL_CORNER")?;
            let text = match raw.trim() {
                "right" => "top-right",
                "left" => "top-left",
                other => other,
            };
            let choice = def.choices.iter().find(|c| c.text.eq_ignore_ascii_case(text))?;
            Some((choice.text.to_owned(), choice.value))
        }
        "overlay_opacity" => {
            let percent = read("LARP_PANEL_OPACITY")?.trim().parse::<u32>().ok()?.clamp(40, 100);
            Some((format!("{percent}%"), f64::from(percent) / 100.0))
        }
        _ => None,
    }
}

pub(super) fn apply(def: &Setting, value: Option<f64>) {
    let value = value.unwrap_or_else(|| {
        def.choices.iter().find(|c| Some(c.text) == layer_default(def)).unwrap().value
    });
    let percent = (value * 100.0).round() as u32;
    match def.key {
        "menu_key" => crate::modules::gameinput::set_menu_key(value as u8),
        "first_person_key" => crate::modules::gameinput::set_first_person_key(value as u8),
        "panel_key" => crate::modules::gameinput::set_perf_key(value as u8),
        "panel_color" => overlay::ask_panel_color((value >= 0.0).then_some(value as u32)),
        "panel_small_detail" => overlay::ask_small_detail(value != 0.0),
        "panel_position" => overlay::ask_panel_position(PanelPosition::from_index(value as u32)),
        "overlay_opacity" => overlay::ask_overlay_opacity(percent),
        "menu_scale" => overlay::ask_menu_scale(percent),
        "panel_scale" => overlay::ask_panel_scale(percent),
        _ => unreachable!("unknown panel property"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{parse, parse_panel_scale_env};

    fn shared_panel_options() -> [&'static Setting; 3] {
        ["panel_position", "menu_scale", "overlay_opacity"].map(|key| {
            super::super::definitions().find(|def| def.key == key).unwrap()
        })
    }

    #[test]
    fn legacy_panel_names_use_the_current_corner_indices_and_opacity_floor() {
        let setting = |key: &str| shared_panel_options().into_iter().find(|s| s.key == key).unwrap();
        let position = setting("panel_position");
        let current = legacy_override(position, |key| {
            assert_eq!(key, "LARP_PANEL_CORNER");
            Some("right".into())
        });
        assert_eq!(current, Some(("top-right".into(), PanelPosition::TopRight as u32 as f64)));
        assert!(legacy_override(position, |_| Some("unknown".into())).is_none());
        for (raw, percent) in [("0", 40), ("25", 40), ("75", 75), ("200", 100)] {
            let current = legacy_override(setting("overlay_opacity"), |key| {
                assert_eq!(key, "LARP_PANEL_OPACITY");
                Some(raw.into())
            });
            assert_eq!(current, Some((format!("{percent}%"), f64::from(percent) / 100.0)));
        }
    }

    #[test]
    fn panel_key_file_choices_exclude_the_settings_key() {
        let def = super::super::definitions().find(|d| d.key == "panel_key").unwrap();
        assert_eq!(layer_default(def), Some("f9"));
        assert_eq!(parse(def, "DEFAULT"), Some(None));
        for (name, vk) in [
            ("F9", 0x78), ("f12", 0x7b), ("Ins", 0x2d), ("PGUP", 0x21), ("PgDn", 0x22),
            ("ScrLk", 0x91), ("PrtSc", 0x2c), ("Off", 0), ("none", 0), ("DISABLED", 0),
        ] {
            let pick = parse(def, name).unwrap().unwrap();
            assert_eq!(def.choices[pick].value, vk as f64, "{name}");
        }
        for invalid in ["f10", "F10", "121", "0x79", "F13", "Space"] {
            assert_eq!(parse(def, invalid), None, "{invalid}");
        }
    }

    #[test]
    fn percentage_ranges_and_all_file_choices_are_unambiguous() {
        for def in shared_panel_options() {
            assert_eq!(parse(def, "default"), Some(None));
            assert_eq!(parse(def, "unknown"), None);
            assert!(def.choices.iter().any(|c| Some(c.text) == layer_default(def)));
            for (i, choice) in def.choices.iter().enumerate() {
                assert_eq!(parse(def, choice.text), Some(Some(i)));
            }
            if def.key == "panel_position" {
                assert_eq!(parse(def, "middle"), None);
                continue;
            }
            let (lo, hi) = if def.key == "menu_scale" { (75, 115) } else { (40, 100) };
            for n in lo..=hi {
                let factor = f64::from(n) / 100.0;
                for text in [format!("{n}"), format!("{n}%"), factor.to_string()] {
                    assert_eq!(parse_panel_scale_env(&text, lo, hi), Some(factor));
                }
                assert_eq!(parse(def, &format!("{n}%")).is_some(), n % 5 == 0);
            }
            for text in [format!("{}%", lo - 1), format!("{}", hi + 1), "NaN".into(), "inf".into()] {
                assert_eq!(parse_panel_scale_env(&text, lo, hi), None);
            }
        }
    }
}
