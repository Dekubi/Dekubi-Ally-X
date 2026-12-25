//! Button remapping (F10, Controls): what each button of the player's pad presses in the game instead. Only in
//! play: the title's menus, map and wheels, and F10, get the buttons as they are. A button keeps what it pressed
//! until it is let go. There is a set of choices on foot and one for each seat; a seat's set with nothing chosen
//! is the on-foot one. A passenger and a swimmer are on foot. From VODKA's `gameinput/remap.rs`.

use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

use super::{
    A, B, DOWN, LEFT, LEFT_SHOULDER, LEFT_STICK, MENU, PadState, RIGHT, RIGHT_SHOULDER, RIGHT_STICK, UP, VIEW, X, Y,
};
use crate::vehicle::Seat;

const COUNT: usize = 16;
/// In the order of the options' choices; the triggers have no bit.
const BUTTONS: [u32; COUNT] = [
    A, B, X, Y, LEFT_SHOULDER, RIGHT_SHOULDER, 0, 0, LEFT_STICK, RIGHT_STICK, UP, DOWN, LEFT, RIGHT, MENU, VIEW,
];
const L2: usize = 6;
const R2: usize = 7;

/// A trigger below this is let go.
const REST: f32 = 0.05;
/// A trigger presses a button from the first on, until it is back under the second.
const PRESS: f32 = 0.5;
const LIFT: f32 = 0.3;

const SETS: usize = 4;
const FOOT: usize = 0;

/// By set (on foot, driving, boat, aircraft) and button: the button pressed, counted from 1; 0 is itself.
static CHOSEN: [[AtomicU8; COUNT]; SETS] = [const { [const { AtomicU8::new(0) }; COUNT] }; SETS];

/// F10's choice for a button, counted from 1.
pub(crate) fn choose(set: u8, button: u8, to: Option<f64>) {
    CHOSEN[usize::from(set)][usize::from(button)].store(to.unwrap_or(0.0) as u8, Relaxed);
}

fn set_of((seat, boat): (Seat, bool)) -> usize {
    match seat {
        Seat::Driver if boat => 2,
        Seat::Driver => 1,
        Seat::AircraftPilot => 3,
        Seat::None | Seat::Passenger => FOOT,
    }
}

/// What each button presses now. `seat` is asked only while a seat has choices of its own.
pub(super) fn wanted(seat: impl FnOnce() -> (Seat, bool)) -> [usize; COUNT] {
    let choices = CHOSEN.each_ref().map(|set| set.each_ref().map(|to| usize::from(to.load(Relaxed))));
    resolve(&choices, seat)
}

fn resolve(choices: &[[usize; COUNT]; SETS], seat: impl FnOnce() -> (Seat, bool)) -> [usize; COUNT] {
    let own = |set: usize| choices[set].iter().any(|&to| to != 0);
    let set = if (FOOT + 1..SETS).any(own) { set_of(seat()) } else { FOOT };
    let set = if own(set) { set } else { FOOT };
    std::array::from_fn(|at| match choices[set][at] {
        to @ 1..=COUNT => to - 1,
        _ => at,
    })
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Held {
    #[default]
    No,
    /// Pressing this one of [`BUTTONS`] until it is let go.
    As(usize),
    /// Down since F10 was open: if remapped, it does nothing until it is let go.
    Passed,
}

/// One pad's buttons.
#[derive(Default)]
pub(super) struct Remap {
    held: [Held; COUNT],
    /// Whether L2 and R2 are pulled far enough to press a button.
    pulled: [bool; 2],
}

impl Remap {
    /// `pad` as the title gets it. `menu`: F10 has the input; `blocked`: the title gets none for now, and what
    /// is held goes on after.
    pub(super) fn apply(
        &mut self,
        pad: PadState,
        menu: bool,
        blocked: bool,
        gameplay: impl Fn() -> bool,
        wanted: &[usize; COUNT],
    ) -> PadState {
        let level = |at: usize| if at == L2 { pad.left_trigger } else { pad.right_trigger };
        let trigger = |at: usize| at == L2 || at == R2;
        let down = |at: usize| if trigger(at) { level(at) > REST } else { pad.buttons & BUTTONS[at] != 0 };
        for (at, &to) in wanted.iter().enumerate() {
            if !down(at) {
                self.held[at] = Held::No;
            } else if menu {
                self.held[at] = Held::Passed;
            } else if !blocked && self.held[at] == Held::No {
                self.held[at] = Held::As(if to == at || !gameplay() { at } else { to });
            }
        }
        for (at, pulled) in [L2, R2].into_iter().zip(&mut self.pulled) {
            *pulled = level(at) >= if *pulled { LIFT } else { PRESS };
        }
        // What each button that is down and not itself presses, if anything.
        let presses = |at: usize| match self.held[at] {
            Held::As(to) => Some(to),
            Held::No | Held::Passed => (wanted[at] == at).then_some(at),
        };
        let mut out = pad;
        for at in (0..COUNT).filter(|&at| presses(at) != Some(at)) {
            match at {
                L2 => out.left_trigger = 0.0,
                R2 => out.right_trigger = 0.0,
                _ => out.buttons &= !BUTTONS[at],
            }
        }
        for at in 0..COUNT {
            let Some(to) = presses(at).filter(|&to| to != at && down(at)) else { continue };
            // A trigger for the other keeps how far it is pulled.
            let pull = if trigger(at) { level(at) } else { 1.0 };
            match to {
                L2 => out.left_trigger = out.left_trigger.max(pull),
                R2 => out.right_trigger = out.right_trigger.max(pull),
                _ if !trigger(at) || self.pulled[at - L2] => out.buttons |= BUTTONS[to],
                _ => {}
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad(buttons: u32) -> PadState {
        PadState { buttons, ..Default::default() }
    }

    fn pulled(left: f32, right: f32) -> PadState {
        PadState { left_trigger: left, right_trigger: right, ..Default::default() }
    }

    /// Each button itself but for these.
    fn with(changes: &[(usize, usize)]) -> [usize; COUNT] {
        let mut wanted = std::array::from_fn(|at| at);
        for &(at, to) in changes {
            wanted[at] = to;
        }
        wanted
    }

    impl Remap {
        fn play(&mut self, pad: PadState, wanted: &[usize; COUNT]) -> PadState {
            self.apply(pad, false, false, || true, wanted)
        }
    }

    #[test]
    fn nothing_chosen_changes_nothing_and_looks_nothing_up() {
        let full = PadState { buttons: 0x3fff, left_trigger: 0.04, right_trigger: 0.7, left_x: 0.2, ..Default::default() };
        let wanted = resolve(&[[0; COUNT]; SETS], || unreachable!());
        assert_eq!(Remap::default().apply(full, false, false, || unreachable!(), &wanted), full);
    }

    #[test]
    fn every_button_can_be_every_other() {
        let press = |at: usize| match at {
            L2 => pulled(1.0, 0.0),
            R2 => pulled(0.0, 1.0),
            _ => pad(BUTTONS[at]),
        };
        for from in 0..COUNT {
            for to in 0..COUNT {
                let (mut remap, wanted) = (Remap::default(), with(&[(from, to)]));
                assert_eq!(remap.play(press(from), &wanted), press(to), "{from} to {to}");
                assert_eq!(remap.play(pad(0), &wanted), pad(0));
            }
        }
    }

    #[test]
    fn two_buttons_swap_and_two_can_press_the_same() {
        let mut remap = Remap::default();
        let swap = with(&[(0, 1), (1, 0)]);
        assert_eq!(remap.play(pad(A), &swap).buttons, B);
        assert_eq!(remap.play(pad(A | B), &swap).buttons, A | B);
        assert_eq!(remap.play(pad(B), &swap).buttons, A);
        let both = with(&[(1, 0), (2, 0)]);
        assert_eq!(remap.play(pad(B | X), &both).buttons, A);
        assert_eq!(remap.play(pad(X), &both).buttons, A);
        assert_eq!(remap.play(pad(0), &both).buttons, 0);
    }

    #[test]
    fn triggers_keep_their_travel_and_press_buttons_once() {
        assert_eq!(Remap::default().play(pulled(0.3, 0.9), &with(&[(L2, R2), (R2, L2)])), pulled(0.9, 0.3));
        let (mut remap, wanted) = (Remap::default(), with(&[(R2, 2)]));
        let seen = [0.1, 0.45, 0.55, 0.45, 0.35, 0.25, 0.45, 0.6, 0.0].map(|r| remap.play(pulled(0.0, r), &wanted));
        assert_eq!(seen.map(|p| p.buttons), [0, 0, X, X, X, 0, 0, X, 0]);
        assert!(seen.iter().all(|p| p.right_trigger == 0.0));
    }

    #[test]
    fn a_hold_keeps_its_press_into_the_games_menus_and_through_a_pause_of_the_input() {
        let (mut remap, wanted) = (Remap::default(), with(&[(1, 14)])); // B is Menu.
        assert_eq!(remap.play(pad(B), &wanted).buttons, MENU);
        // The pause menu opened by it.
        assert_eq!(remap.apply(pad(B), false, false, || false, &wanted).buttons, MENU);
        remap.play(pad(0), &wanted);
        // There B is B, also while the menu closes with it held.
        assert_eq!(remap.apply(pad(B), false, false, || false, &wanted).buttons, B);
        assert_eq!(remap.play(pad(B), &wanted).buttons, B);
        remap.play(pad(0), &wanted);
        // Pipelines compile: no input for a moment, then the same hold.
        assert_eq!(remap.play(pad(B), &wanted).buttons, MENU);
        remap.apply(pad(B), false, true, || unreachable!(), &wanted);
        assert_eq!(remap.play(pad(B), &wanted).buttons, MENU);
        // Pressed during it: a press when it ends.
        remap.apply(pad(0), false, true, || unreachable!(), &wanted);
        remap.apply(pad(B), false, true, || unreachable!(), &wanted);
        assert_eq!(remap.play(pad(B), &wanted).buttons, MENU);
        // A change of the choice waits for the next press.
        assert_eq!(remap.play(pad(B), &with(&[])).buttons, MENU);
        remap.play(pad(0), &wanted);
        assert_eq!(remap.play(pad(B), &with(&[])).buttons, B);
    }

    #[test]
    fn a_remapped_hold_through_f10_does_nothing_until_it_is_let_go() {
        let (mut remap, wanted) = (Remap::default(), with(&[(0, 2)]));
        assert_eq!(remap.play(pad(A | Y), &wanted).buttons, X | Y);
        remap.apply(pad(A | Y), true, true, || unreachable!(), &wanted);
        assert_eq!(remap.play(pad(A | Y), &wanted).buttons, Y);
        assert_eq!(remap.play(pad(0), &wanted).buttons, 0);
        assert_eq!(remap.play(pad(A), &wanted).buttons, X);
    }

    #[test]
    fn each_seat_has_its_own_buttons_and_follows_on_foot_until_one_is_chosen() {
        let mut choices = [[0; COUNT]; SETS];
        choices[FOOT][0] = 3;
        assert_eq!(resolve(&choices, || unreachable!()), with(&[(0, 2)]));
        choices[1][2] = 1;
        let seat = |seat, boat| resolve(&choices, || (seat, boat));
        assert_eq!(seat(Seat::Driver, false), with(&[(2, 0)]));
        for (s, boat) in [(Seat::Driver, true), (Seat::AircraftPilot, false), (Seat::Passenger, false), (Seat::None, false)] {
            assert_eq!(seat(s, boat), with(&[(0, 2)]), "{s:?}");
        }
        // A button held while the seat changes keeps what it pressed.
        let mut remap = Remap::default();
        assert_eq!(remap.play(pad(X), &seat(Seat::None, false)).buttons, X);
        assert_eq!(remap.play(pad(X), &seat(Seat::Driver, false)).buttons, X);
    }
}
