//! The overlay's Dekubi dark-emerald theme (Dekubi-Ally-X, GPL-3.0-or-later):
//! the colours of the panels and of the painted settings menu
//! (`larp_hle::settings`) come from here.

/// The title band and the deepest shade: `#0A1410`.
pub const BACKGROUND: [u8; 3] = [0x0A, 0x14, 0x10];
/// The panels' fill: `#11201A`.
pub const PANEL: [u8; 3] = [0x11, 0x20, 0x1A];
/// The accent (headings, values on, the selection's edge): `#00E676`.
pub const ACCENT: [u8; 3] = [0x00, 0xE6, 0x76];
/// The accent at half strength, for borders.
pub const ACCENT_DIM: [u8; 3] = [0x00, 0x73, 0x3B];
/// The selected row's band: the accent under the panel.
pub const SELECTED: [u8; 3] = [0x0B, 0x3B, 0x26];
/// A rule across a panel.
pub const RULE: [u8; 3] = [0x1F, 0x3A, 0x2E];
/// Body text, and text that stands back.
pub const TEXT: [u8; 3] = [0xD6, 0xE6, 0xDD];
pub const DIM: [u8; 3] = [0x7A, 0x94, 0x88];

#[cfg(test)]
mod tests {
    use super::*;

    /// The owner's colours: a change here is a decision, not a drift.
    #[test]
    fn the_theme_is_dekubi_emerald() {
        let hex = |c: [u8; 3]| format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
        assert_eq!(hex(BACKGROUND), "#0A1410");
        assert_eq!(hex(PANEL), "#11201A");
        assert_eq!(hex(ACCENT), "#00E676");
    }
}
