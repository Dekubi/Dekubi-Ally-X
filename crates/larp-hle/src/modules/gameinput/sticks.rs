//! The sensitivity and curve F10 gives each stick of the player's own pad during play. Only the length changes,
//! so the direction stays. The title's menus and wheels need the full push to select and get the stick as it
//! comes, as do the sticks the keyboard and mouse make.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use super::PadState;

/// One stick's settings; the left stick's, then the right one's.
struct Response {
    percent: AtomicU32,
    quadratic: AtomicBool,
}

static STICKS: [Response; 2] = [const { Response { percent: AtomicU32::new(100), quadratic: AtomicBool::new(false) } }; 2];

/// 1 leaves the stick as it comes.
pub(crate) fn set_sensitivity(right: bool, factor: f64) {
    STICKS[usize::from(right)].percent.store((factor * 100.0).round() as u32, Relaxed);
}

/// Whether the stick moves less near its rest.
pub(crate) fn set_quadratic(right: bool, on: bool) {
    STICKS[usize::from(right)].quadratic.store(on, Relaxed);
}

/// A stick at (`x`, `y`). Most pads reach past 1 on the diagonals: that is then the full push.
fn shape(x: f32, y: f32, percent: u32, quadratic: bool) -> (f32, f32) {
    let reach = x.hypot(y);
    if (percent, quadratic) == (100, false) || reach == 0.0 || !reach.is_finite() {
        return (x, y);
    }
    let pushed = reach.min(1.0);
    let eased = if quadratic { pushed * pushed } else { pushed };
    let scale = (eased * percent as f32 / 100.0).min(1.0) / pushed;
    (x * scale, y * scale)
}

pub(super) fn shaped(mut pad: PadState, gameplay: impl FnOnce() -> bool) -> PadState {
    let [left, right] = [0, 1].map(|i| (STICKS[i].percent.load(Relaxed), STICKS[i].quadratic.load(Relaxed)));
    if (left, right) != ((100, false), (100, false)) && gameplay() {
        (pad.left_x, pad.left_y) = shape(pad.left_x, pad.left_y, left.0, left.1);
        (pad.right_x, pad.right_y) = shape(pad.right_x, pad.right_y, right.0, right.1);
    }
    pad
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_response_keeps_the_direction_and_the_range() {
        let near = |a: (f32, f32), b: (f32, f32)| {
            assert!((a.0 - b.0).abs() < 1e-5 && (a.1 - b.1).abs() < 1e-5, "{a:?} {b:?}");
        };
        assert_eq!(shape(0.013, -0.2, 100, false), (0.013, -0.2));
        near(shape(0.5, 0.0, 100, true), (0.25, 0.0));
        near(shape(-1.0, 0.0, 100, true), (-1.0, 0.0));
        near(shape(0.9, 0.9, 100, true), (0.9, 0.9));
        near(shape(1.0, 0.0, 50, false), (0.5, 0.0));
        near(shape(0.4, 0.2, 150, false), (0.6, 0.3));
        near(shape(0.8, 0.0, 200, false), (1.0, 0.0));
        assert_eq!(shape(0.0, 0.0, 50, true), (0.0, 0.0));
    }

    #[test]
    fn only_play_is_shaped_and_only_when_asked() {
        let pad = PadState { left_x: 1.0, right_y: 0.5, ..Default::default() };
        assert_eq!(shaped(pad, || unreachable!()), pad, "nothing is looked up for the defaults");
        set_sensitivity(false, 0.25);
        set_quadratic(true, true);
        let menu = shaped(pad, || false);
        let play = shaped(pad, || true);
        set_sensitivity(false, 1.0);
        set_quadratic(true, false);
        assert_eq!(menu, pad);
        assert_eq!(play, PadState { left_x: 0.25, right_y: 0.25, ..pad });
    }
}
