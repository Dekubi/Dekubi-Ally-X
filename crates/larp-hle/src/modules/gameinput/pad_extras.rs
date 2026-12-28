//! Two opt-in controls of the joined pad, from Larp More Better 0.9.0.
//!
//! - `LARP_PAD_FIRST_PERSON=stick_clicks|square_dpad_down`: that chord does
//!   what the first-person key does.
//! - `LARP_PAD_PARTIAL_TRIGGER=1|auto` (upstream: auto): steady pressure for
//!   triggers that are only on or off. With a full trigger held, press both
//!   sticks, then D-pad up or down changes the pressure. `auto` acts on the
//!   right trigger alone, and never on a pad seen to report a part press.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use super::{DOWN, LEFT_STICK, PadState, RIGHT_STICK, UP, X};

const CLICKS: u32 = LEFT_STICK | RIGHT_STICK;
const SQUARE_DOWN: u32 = X | DOWN;

fn chord(value: Option<&str>) -> u32 {
    match value.map(str::trim) {
        Some("stick_clicks") => CLICKS,
        Some("square_dpad_down") => SQUARE_DOWN,
        _ => 0,
    }
}

fn first_person_chord() -> u32 {
    static CHORD: OnceLock<u32> = OnceLock::new();
    *CHORD.get_or_init(|| chord(larp_gpu::startup::var("LARP_PAD_FIRST_PERSON").ok().as_deref()))
}

fn full(pad: &PadState) -> bool {
    pad.left_trigger >= 1.0 || pad.right_trigger >= 1.0
}

/// Whether the pad holds the first-person chord. Not with a full trigger:
/// those clicks change the trigger's pressure.
pub(super) fn first_person_held(pad: &PadState) -> bool {
    holds(first_person_chord(), pad) && ARMED.load(Ordering::Relaxed)
}

/// In play, and the chord was not carried in from a menu.
static ARMED: AtomicBool = AtomicBool::new(false);

fn armed(was: bool, idle: bool, held: bool) -> bool {
    !idle && (was || !held)
}

fn holds(chord: u32, pad: &PadState) -> bool {
    chord != 0 && pad.buttons & chord == chord && !full(pad)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Off,
    Auto,
    Forced,
}

fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| match larp_gpu::startup::var("LARP_PAD_PARTIAL_TRIGGER").as_deref().map(str::trim) {
        Ok("1") => Mode::Forced,
        Ok("auto") => Mode::Auto,
        _ => Mode::Off,
    })
}

#[derive(Default)]
pub(super) struct PadExtras {
    /// Chord buttons kept from the title until each is released.
    hidden: u32,
    analog_seen: bool,
    latched: bool,
    steps: u32,
    /// The pressure, in hundredths; none before the first use.
    level: Option<u8>,
}

impl PadExtras {
    /// `idle`: a menu is open or the title is not in play.
    pub(super) fn apply(&mut self, pad: PadState, idle: impl Fn() -> bool) -> PadState {
        let (chord, mode) = (first_person_chord(), mode());
        if chord == 0 && mode == Mode::Off {
            return pad;
        }
        let idle = idle();
        ARMED.store(armed(ARMED.load(Ordering::Relaxed), idle, holds(chord, &pad)), Ordering::Relaxed);
        self.step(pad, chord, mode, idle)
    }

    fn step(&mut self, mut pad: PadState, chord: u32, mode: Mode, idle: bool) -> PadState {
        if idle {
            (self.hidden, self.latched, self.steps) = (0, false, 0);
            return pad;
        }
        // The stick clicks stay: they are the title's Focus.
        if chord == SQUARE_DOWN && holds(chord, &pad) {
            self.hidden = chord;
        }
        self.hidden &= pad.buttons;
        pad.buttons &= !self.hidden;
        if mode != Mode::Off {
            self.press_partly(&mut pad, mode);
        }
        pad
    }

    fn press_partly(&mut self, pad: &mut PadState, mode: Mode) {
        let part = |t: f32| t > 0.02 && t < 0.98;
        self.analog_seen |= part(pad.left_trigger) || part(pad.right_trigger);
        let clicks = pad.buttons & CLICKS;
        if clicks == 0 {
            self.latched = false;
        } else if clicks == CLICKS {
            self.latched |= match mode {
                Mode::Forced => full(pad),
                Mode::Auto => !self.analog_seen && pad.right_trigger >= 1.0 && pad.left_trigger < 1.0,
                Mode::Off => false,
            };
        }
        if !self.latched {
            self.steps = 0;
            return;
        }
        let steps = pad.buttons & (UP | DOWN);
        let new = steps & !std::mem::replace(&mut self.steps, steps);
        let level = self.level.get_or_insert(50);
        if new & UP != 0 {
            *level = (*level + 10).min(100);
        }
        if new & DOWN != 0 {
            *level = level.saturating_sub(10);
        }
        let most = f32::from(*level) / 100.0;
        pad.buttons &= !(CLICKS | UP | DOWN);
        pad.left_trigger = pad.left_trigger.min(most);
        pad.right_trigger = pad.right_trigger.min(most);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad(buttons: u32, right_trigger: f32) -> PadState {
        PadState { buttons, right_trigger, ..PadState::default() }
    }

    #[test]
    fn the_camera_chord_is_kept_from_the_title_until_released() {
        assert_eq!([None, Some("off"), Some("stick_clicks")].map(chord), [0, 0, CLICKS]);
        assert!(!holds(0, &pad(0, 0.0)), "off holds nothing");
        assert!(holds(SQUARE_DOWN, &pad(SQUARE_DOWN, 0.0)) && !holds(SQUARE_DOWN, &pad(SQUARE_DOWN, 1.0)));
        let mut extras = PadExtras::default();
        let mut step = |buttons, idle| extras.step(pad(buttons, 0.0), SQUARE_DOWN, Mode::Off, idle).buttons;
        assert_eq!(step(X, false), X);
        assert_eq!(step(SQUARE_DOWN, false), 0);
        assert_eq!(step(X, false), 0, "one button of the chord still held");
        assert_eq!(step(0, false), 0);
        assert_eq!(step(X, false), X);
        assert_eq!(step(SQUARE_DOWN, true), SQUARE_DOWN, "menus see every button");
    }

    #[test]
    fn a_chord_held_since_a_menu_does_nothing_until_it_is_pressed_again() {
        assert!(!armed(true, true, true));
        assert!(!armed(false, false, true));
        assert!(armed(false, false, false));
        assert!(armed(true, false, true));
    }

    #[test]
    fn a_digital_trigger_takes_a_steady_pressure_while_both_sticks_are_pressed() {
        let mut extras = PadExtras::default();
        let mut step = |buttons, trigger| extras.step(pad(buttons, trigger), 0, Mode::Auto, false);
        assert_eq!(step(0, 1.0).right_trigger, 1.0);
        let held = step(CLICKS, 1.0);
        assert_eq!((held.buttons, held.right_trigger), (0, 0.5));
        assert_eq!(step(CLICKS | UP, 1.0).right_trigger, 0.6);
        assert_eq!(step(CLICKS | UP, 1.0).right_trigger, 0.6, "one step a press");
        assert_eq!(step(0, 1.0).right_trigger, 1.0);
        step(0, 0.4);
        assert_eq!(step(CLICKS, 1.0), pad(CLICKS, 1.0), "auto leaves a pad with real triggers alone");
    }
}
