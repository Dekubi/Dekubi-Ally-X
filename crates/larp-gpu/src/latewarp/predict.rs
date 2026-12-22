//! Where the camera will be looking when a frame is shown: the mouse and stick prediction of
//! Frame Warp.
//!
//! The math (the mouse's rate, the stick's from the camera's own turn rate, the slow-pan fade,
//! the even time to the warp, the soft radial limit and its budget, the eased calibration)
//! after tomk134/vodka-fw (`02792df`, and Build 21 `0ede3b2`; tomk134, tomgks#1371) and VODKA 0.7.5
//! (skuza-oss), GPL-3.0-or-later; the median calibrator after chasmlol/reflex2-framewarp-reshade
//! (MIT, notice in `latewarp.rs`).
//!
//! Ours: a frame's input is the one the title made its camera from (`latewarp::baseline_for_view`),
//! the state moves once per rendered frame while each shown frame only asks for its turn, and a
//! generated frame is turned from its own half-way camera.
//!
//! Turns are `[right, down]` in radians, about the world's up (Z) and the camera's right.

use std::collections::VecDeque;

type M4 = [[f32; 4]; 4];

/// Input older than this predicts nothing. (VODKA: 100 ms; at 20 to 30 fps with frame
/// generation a frame is shown later than that after its input.)
const MAX_AGE_NS: u64 = 250_000_000;
/// Two frames further apart than this are no turn to learn from.
const MAX_FRAME_NS: u64 = 120_000_000;

/// The input a frame's camera was made from.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Baseline {
    /// Raw mouse counts so far.
    pub(crate) mouse: (i64, i64),
    /// The shaped stick's integral so far (right and down, seconds of full deflection).
    pub(crate) stick: [f64; 2],
    /// When the title read them.
    pub(crate) ns: u64,
    /// The title's own radians per count at that time (0: not known).
    pub(crate) scale: [f32; 2],
    /// The title takes the mouse for its camera.
    pub(crate) mouse_read: bool,
    /// Found among the cameras the title handed over; else this is the input at the dispatch.
    pub(crate) matched: bool,
    pub(crate) vehicle: bool,
}

/// What a shown frame may ask for besides the prediction.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tuning {
    /// The greatest turn (radians) with nothing narrowing it.
    pub(crate) reach: f64,
    /// Radians per count to use in place of the learned ones.
    pub(crate) manual_scale: Option<f64>,
    /// -1 for an axis to turn over.
    pub(crate) sign: [f64; 2],
    /// The part of the stick's vertical prediction to use.
    pub(crate) stick_pitch: f64,
    pub(crate) first_person: bool,
}

/// `(right, down, moved)` from `prev` to `cur` (`WorldToView`, row vectors, Z up).
pub(crate) fn camera_delta(prev: &M4, cur: &M4) -> (f64, f64, f64) {
    let fwd = |m: &M4| [0, 1, 2].map(|i| -f64::from(m[i][2]));
    let (p, c) = (fwd(prev), fwd(cur));
    let yaw = (p[1] * c[0] - p[0] * c[1]).atan2(p[0] * c[0] + p[1] * c[1]);
    let elevation = |f: [f64; 3]| f[2].atan2(f[0].hypot(f[1]));
    let (a, b) = (position(prev), position(cur));
    let moved = (0..3).map(|i| (b[i] - a[i]).powi(2)).sum::<f64>().sqrt();
    (yaw, elevation(p) - elevation(c), moved)
}

/// Where the camera of a `WorldToView` is.
pub(crate) fn position(m: &M4) -> [f64; 3] {
    [0, 1, 2].map(|i| -(0..3).map(|j| f64::from(m[3][j]) * f64::from(m[i][j])).sum::<f64>())
}

/// The part of a predicted turn that is made, by its speed (radians/s): none under 1 deg/s, all
/// of it from 4 deg/s. A lead that small cannot be seen, and its unevenness can.
fn slow_fade(speed: f64) -> f64 {
    let t = ((speed.to_degrees() - 1.0) / 3.0).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `x` (not negative) as it is up to three quarters of `limit`, then ever closer to it.
fn soft_clamp(x: f64, limit: f64) -> f64 {
    let knee = limit * 0.75;
    if x <= knee {
        return x;
    }
    let (excess, span) = (x - knee, limit - knee);
    knee + span * (excess / (excess + span))
}

fn radial_clamp(turn: [f64; 2], limit: f64) -> [f64; 2] {
    let mag = turn[0].hypot(turn[1]);
    if !mag.is_finite() || mag < 1e-10 || limit <= 0.0 {
        return [0.0; 2];
    }
    turn.map(|x| x * soft_clamp(mag, limit) / mag)
}

/// Radial dead zone and a gentle curve, as the title's own stick camera.
fn stick_curve(x: f64, y: f64) -> [f64; 2] {
    const DEADZONE: f64 = 0.12;
    let mag = x.hypot(y);
    if mag <= DEADZONE || !mag.is_finite() {
        return [0.0; 2];
    }
    let norm = ((mag - DEADZONE) / (1.0 - DEADZONE)).min(1.0);
    let scale = norm * (0.45 + 0.55 * norm) / mag;
    [x * scale, y * scale]
}

const CAL_WINDOW: usize = 15;
const CAL_MIN_SAMPLES: usize = 8;
const TRUST_MOST: i32 = 24;
const TRUST_ON: i32 = 10;
const TRUST_CUT: i32 = 3;
const MIN_COUNTS: f64 = 6.0;
const MAX_COUNTS: f64 = 4000.0;
const MIN_PER_COUNT: f64 = 2e-5;

/// One axis' radians per mouse count (signed), and how far it is to be believed.
#[derive(Clone, Default)]
struct Axis {
    per_count: f64,
    /// The title's own, when last given.
    told: f64,
    known: bool,
    window: [f64; CAL_WINDOW],
    count: usize,
    next: usize,
    trust: i32,
    /// The trust's smoothstep, eased, so trust won and lost a frame at a time does not shake
    /// the prediction.
    eased: f64,
}

impl Axis {
    /// One frame: `counts` turned the camera by `angle`; `scale` is the title's own radians per
    /// count (0: not known).
    fn observe(&mut self, counts: f64, angle: f64, scale: f64) {
        if scale.is_finite()
            && scale.abs() >= MIN_PER_COUNT
            && (!self.known || (scale - self.told).abs() > 0.04 * self.told.abs())
        {
            // The title's word: believed as much as the last scale was (aiming down sights).
            *self = Self {
                per_count: scale,
                told: scale,
                known: true,
                trust: self.trust.max(5),
                eased: self.eased,
                ..Self::default()
            };
        }
        self.judge(counts, angle);
        let w = (f64::from(self.trust) / f64::from(TRUST_ON)).clamp(0.0, 1.0);
        let w = w * w * (3.0 - 2.0 * w);
        self.eased += (w - self.eased) * if w < self.eased { 0.5 } else { 0.35 };
    }

    fn judge(&mut self, counts: f64, angle: f64) {
        if counts == 0.0 {
            // The camera turned on its own: a cutscene, auto-centring, smoothing's tail.
            if angle.abs() > 0.01 {
                self.trust = (self.trust - TRUST_CUT).max(0);
            }
            return;
        }
        if self.known {
            let told = self.per_count * counts;
            let allowed = (1.5 * self.per_count.abs()).min(0.0025) + 0.2 * told.abs();
            self.trust = if (angle - told).abs() <= allowed {
                (self.trust + 1).min(TRUST_MOST)
            } else {
                (self.trust - TRUST_CUT).max(0)
            };
        }
        if !(MIN_COUNTS..=MAX_COUNTS).contains(&counts.abs()) {
            return;
        }
        self.window[self.next] = angle / counts;
        self.next = (self.next + 1) % CAL_WINDOW;
        self.count = (self.count + 1).min(CAL_WINDOW);
        if self.count < CAL_MIN_SAMPLES {
            return;
        }
        let mut sorted = self.window;
        let sorted = &mut sorted[..self.count];
        sorted.sort_by(f64::total_cmp);
        let middle = sorted[self.count / 2];
        let agree = sorted
            .iter()
            .filter(|&&v| (v - middle).abs() <= 0.15 * middle.abs())
            .count();
        // A smoothed camera can lag its input by some frames: that must not turn a known axis
        // over, or make it many times stronger.
        if middle.abs() >= MIN_PER_COUNT
            && agree * 10 >= self.count * 6
            && (!self.known || (0.15..=3.0).contains(&(middle / self.per_count)))
        {
            self.per_count = middle;
            self.known = true;
        }
    }

    fn weighted(&self) -> f64 {
        self.per_count * self.eased
    }
}

#[derive(Clone, Copy)]
struct Sample {
    ns: u64,
    x: i64,
    y: i64,
}

/// The turn for one shown frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Turn {
    pub(crate) turn: [f64; 2],
    /// How long after its input the frame is shown.
    pub(crate) age_ms: f64,
}

/// Present slots with a time to the warp of their own (the title's frame, then the generated).
const SLOTS: usize = 4;

pub(crate) struct Predictor {
    mouse: (i64, i64),
    history: VecDeque<Sample>,
    /// The stick now (right and down, shaped), its integral, and when it was read.
    stick: [f64; 2],
    stick_sum: [f64; 2],
    stick_ns: u64,
    axes: [Axis; 2],
    prev: Option<(M4, Baseline)>,
    /// The mouse turned the last frame's camera.
    mouse_turned: bool,
    /// The camera's own turn rate (radians/s), smoothed the more the slower it turns. The stick
    /// is predicted from it: the title eases its stick camera in ways no fixed gain follows.
    cam_rate: [f64; 2],
    cam_ns: u64,
    /// Smoothed seconds between rendered frames.
    frame_s: f64,
    /// Mean stick over the last frame.
    stick_mean: [f64; 2],
    /// The camera direction a reversed stick has not yet turned round.
    old_way: [f64; 2],
    /// Smoothed seconds from a frame's input to its warp.
    span: [f64; SLOTS],
    /// The part of the reach long frames leave.
    budget: f64,
}

impl Predictor {
    pub(crate) fn new() -> Self {
        Self {
            mouse: (0, 0),
            history: VecDeque::with_capacity(512),
            stick: [0.0; 2],
            stick_sum: [0.0; 2],
            stick_ns: 0,
            axes: Default::default(),
            prev: None,
            mouse_turned: false,
            cam_rate: [0.0; 2],
            cam_ns: 0,
            frame_s: 0.0,
            stick_mean: [0.0; 2],
            old_way: [0.0; 2],
            span: [0.0; SLOTS],
            budget: 0.7,
        }
    }

    pub(crate) fn mouse(&self) -> (i64, i64) {
        self.mouse
    }

    /// The stick's integral up to `now`.
    pub(crate) fn stick_at(&self, now: u64) -> [f64; 2] {
        let s = (now.saturating_sub(self.stick_ns) as f64 * 1e-9).min(0.05);
        [0, 1].map(|i| self.stick_sum[i] + self.stick[i] * s)
    }

    pub(crate) fn push_mouse(&mut self, ns: u64, dx: i32, dy: i32) {
        self.mouse.0 += i64::from(dx);
        self.mouse.1 += i64::from(dy);
        if self.history.len() >= 512 {
            self.history.pop_front();
        }
        self.history.push_back(Sample { ns, x: self.mouse.0, y: self.mouse.1 });
    }

    /// The right stick as the title gets it (up positive).
    pub(crate) fn push_stick(&mut self, ns: u64, x: f32, y: f32) {
        self.stick_sum = self.stick_at(ns);
        self.stick = stick_curve(f64::from(x), -f64::from(y));
        self.stick_ns = ns;
    }

    /// Forgets the camera's recent motion (a cut, a hitch, another seat). What a count of the
    /// mouse turns stays known: it does not change with a cut.
    fn forget(&mut self) {
        self.mouse_turned = false;
        self.cam_rate = [0.0; 2];
        self.cam_ns = 0;
        self.frame_s = 0.0;
        self.stick_mean = [0.0; 2];
        self.old_way = [0.0; 2];
        self.span = [0.0; SLOTS];
    }

    /// A rendered frame, once: its camera and the input that made it.
    pub(crate) fn observe(&mut self, view: &M4, input: Baseline, now: u64, reset: bool) {
        let Some((v, p)) = self.prev.replace((*view, input)) else {
            return;
        };
        // The same camera again (a second dispatch, or a title standing still).
        if !reset && input.ns <= p.ns {
            return;
        }
        let dt = input.ns.saturating_sub(p.ns);
        let (yaw, pitch, moved) = camera_delta(&v, view);
        let up = |m: &M4| [0, 1, 2].map(|i| f64::from(m[i][1]));
        let (a, b) = (up(&v), up(view));
        if reset
            || dt == 0
            || dt > MAX_FRAME_NS
            || (input.mouse_read, input.vehicle) != (p.mouse_read, p.vehicle)
            || yaw.hypot(pitch) > 0.61
            || moved > 6.0
            || a[0] * b[0] + a[1] * b[1] + a[2] * b[2] < 0.9
        {
            self.forget();
            return;
        }
        // The input at the dispatch and the one the camera was made from are apart: nothing is
        // learned across a change from one to the other. The motion known so far still holds: a
        // single frame not matched must not drop the lead.
        if input.matched != p.matched {
            return;
        }
        let mouse = [
            (input.mouse.0 - p.mouse.0) as f64,
            (input.mouse.1 - p.mouse.1) as f64,
        ];
        let seconds = dt as f64 * 1e-9;
        let stick = [0, 1].map(|i| (input.stick[i] - p.stick[i]) / seconds);
        let stick_idle = stick.iter().all(|s| s.abs() < 1e-6);
        self.mouse_turned = input.mouse_read && mouse != [0.0; 2];
        if stick_idle && input.mouse_read {
            for (i, angle) in [yaw, pitch].into_iter().enumerate() {
                self.axes[i].observe(mouse[i], angle, f64::from(input.scale[i]));
            }
        }

        // A slow pan's rate is smoothed over about a quarter second, a fast turn's over about a
        // frame: unevenness is all there is to see of the one, start and stop of the other.
        self.frame_s = if self.frame_s == 0.0 {
            seconds
        } else {
            self.frame_s + (seconds - self.frame_s) * 0.1
        };
        let seen = [yaw / self.frame_s, pitch / self.frame_s];
        let fresh = self.cam_ns != 0 && now.saturating_sub(self.cam_ns) < 150_000_000;
        let speed = seen[0]
            .hypot(seen[1])
            .max(self.cam_rate[0].hypot(self.cam_rate[1]))
            .to_degrees();
        let quick = ((speed - 4.0) / 36.0).clamp(0.0, 1.0);
        let follow = if fresh {
            1.0 - (-seconds / (0.27 - 0.233 * quick)).exp()
        } else {
            1.0
        };
        for i in 0..2 {
            let reversed = self.stick_mean[i] * stick[i] < 0.0;
            if self.old_way[i] != 0.0 {
                let still = stick[i].abs() >= 0.02 && !reversed && seen[i] * self.old_way[i] > 0.0;
                self.cam_rate[i] = if still { 0.0 } else { seen[i] };
                if !still {
                    self.old_way[i] = 0.0;
                }
            } else if self.cam_rate[i] * seen[i] < 0.0 {
                self.cam_rate[i] = seen[i];
            } else if reversed {
                // The stick is over the other way and the camera still carries on: that way is
                // not led until the camera follows.
                let carried = if self.cam_rate[i] != 0.0 { self.cam_rate[i] } else { seen[i] };
                self.old_way[i] = if carried == 0.0 { 0.0 } else { carried.signum() };
                self.cam_rate[i] = 0.0;
            } else {
                self.cam_rate[i] += (seen[i] - self.cam_rate[i]) * follow;
            }
        }
        self.cam_ns = now;
        self.stick_mean = stick;
        self.budget += ((0.0167 / seconds).clamp(0.45, 1.0) - self.budget) * 0.2;
    }

    /// The mouse's rate (counts/s) from its last reports up to `now`: over as many as make 16
    /// counts and at least 8 ms, back to 150 ms, so a slow pan reads as evenly as a fast one.
    /// `None` once the reports have stopped.
    fn mouse_rate(&self, now: u64) -> Option<[f64; 2]> {
        let mut back = self.history.iter().rev().skip_while(|s| s.ns > now);
        let last = back.next()?;
        let gap = now - last.ns;
        if gap >= 80_000_000 {
            return None;
        }
        let (mut first, mut reports) = (last, 0u64);
        for s in back {
            let span = last.ns.saturating_sub(s.ns);
            if span > 150_000_000 {
                break;
            }
            first = s;
            reports += 1;
            let travel = ((last.x - s.x) as f64).hypot((last.y - s.y) as f64);
            if travel >= 16.0 && span >= 8_000_000 {
                break;
            }
        }
        let span = last.ns.saturating_sub(first.ns);
        // Stopped: nothing for three report intervals (at least 12 ms).
        if reports == 0 || span < 8_000_000 || gap > (3 * span / reports).max(12_000_000) {
            return None;
        }
        let seconds = span.max((now - first.ns).saturating_sub(2_000_000)) as f64 * 1e-9;
        Some([
            (last.x - first.x) as f64 / seconds,
            (last.y - first.y) as f64 / seconds,
        ])
    }

    /// The stick's turn rate (radians/s): the camera's own, by how the stick is held now against
    /// its mean over that frame. An axis let go, turned round or barely held predicts nothing.
    fn stick_rate(&self, now: u64, pitch: f64) -> [f64; 2] {
        if now.saturating_sub(self.stick_ns) >= 50_000_000
            || self.cam_ns == 0
            || now.saturating_sub(self.cam_ns) >= 150_000_000
        {
            return [0.0; 2];
        }
        let held = |i: usize| {
            let (now, mean) = (self.stick[i], self.stick_mean[i]);
            if mean.abs() < 0.02 || now * mean <= 0.0 {
                0.0
            } else {
                (now / mean).min(1.25)
            }
        };
        let rate = [self.cam_rate[0] * held(0), self.cam_rate[1] * held(1) * pitch];
        let part = slow_fade(rate[0].hypot(rate[1]));
        rate.map(|r| r * part)
    }

    /// The turn for a frame made from `input` and shown `now`, from the camera its picture has.
    ///
    /// `behind`: how far that camera is behind the frame's own (a generated frame's half-way
    /// camera; zero for the title's frame). It is made up only as far as the turn is the
    /// player's and is led at all: elsewhere the generated frame stays half-way, or a pan would
    /// step twice as far half as often. `slot` 0 is the title's frame, 1.. the generated ones.
    pub(crate) fn turn(
        &mut self,
        input: &Baseline,
        behind: [f64; 2],
        zoom: f64,
        slot: usize,
        now: u64,
        tuning: &Tuning,
    ) -> Turn {
        let age = now.saturating_sub(input.ns);
        if self.cam_ns == 0 || input.ns == 0 || age >= MAX_AGE_NS {
            return Turn::default();
        }
        // The warp runs some milliseconds earlier or later after its input from frame to frame
        // while frames are shown evenly: the turn is that of the smoothed time.
        let raw_span = age as f64 * 1e-9;
        let span = &mut self.span[slot.min(SLOTS - 1)];
        let mut even = 1.0;
        if raw_span > 0.002 {
            *span = if *span == 0.0 { raw_span } else { *span + (raw_span - *span) * 0.08 };
            even = (*span / raw_span).clamp(0.6, 1.6);
        }
        let reach = if *span > 0.0 { *span } else { raw_span };

        let left = if input.mouse_read {
            [
                (self.mouse.0 - input.mouse.0) as f64,
                (self.mouse.1 - input.mouse.1) as f64,
            ]
        } else {
            [0.0; 2]
        };
        let stick_held = self.stick != [0.0; 2] || self.stick_mean.iter().any(|s| s.abs() >= 0.02);
        // A nudge of the mouse does not take the camera from a held stick.
        let least = if stick_held { 8.0 } else { 1.0 };
        let moved = left[0].hypot(left[1]) >= least;
        let (turn, driven) = if moved || (!stick_held && self.mouse_turned) {
            let scale: [f64; 2] = std::array::from_fn(|i| {
                tuning.manual_scale.unwrap_or_else(|| self.axes[i].weighted()) * tuning.sign[i]
            });
            // Many counts are the turn itself. A few are one more or less from frame to frame, a
            // large part of a slow pan's step: there it is the mouse's rate over the even time.
            let rate = self.mouse_rate(now).unwrap_or([0.0; 2]);
            let exact = ((left[0].hypot(left[1]) - 2.0) / 6.0).clamp(0.0, 1.0);
            let turn: [f64; 2] = std::array::from_fn(|i| {
                scale[i] * (exact * left[i] * even + (1.0 - exact) * rate[i] * reach)
            });
            let part = if reach > 0.0 { slow_fade(turn[0].hypot(turn[1]) / reach) } else { 1.0 };
            let believed = if tuning.manual_scale.is_some() {
                1.0
            } else {
                self.axes[0].eased.max(self.axes[1].eased)
            };
            (turn.map(|t| t * part), believed)
        } else if stick_held {
            let rate = self.stick_rate(now, tuning.stick_pitch);
            (rate.map(|r| r * reach), 1.0)
        } else {
            ([0.0; 2], 0.0)
        };
        let speed = self.cam_rate[0]
            .hypot(self.cam_rate[1])
            .max(if reach > 0.0 { turn[0].hypot(turn[1]) / reach } else { 0.0 });
        let made_up = driven * slow_fade(speed);

        // Less reach where the warp's edges show most: behind the player, in a vehicle, zoomed
        // in, and at long frames.
        let profile = if tuning.first_person {
            1.0
        } else if input.vehicle {
            0.36
        } else {
            0.68
        };
        let limit = tuning.reach * profile * self.budget * zoom;
        let turn = std::array::from_fn(|i| turn[i] + behind[i] * made_up);
        Turn {
            turn: radial_clamp(turn, limit),
            age_ms: raw_span * 1e3,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::latewarp::turned;

    const MS: u64 = 1_000_000;

    /// A camera looking level along +Y (Z up), at the origin.
    fn level() -> M4 {
        [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, -1.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ]
    }

    fn tuning() -> Tuning {
        Tuning {
            reach: 1.9f64.to_radians(),
            manual_scale: None,
            sign: [1.0; 2],
            stick_pitch: 0.0,
            first_person: true,
        }
    }

    #[test]
    fn a_turn_is_seen_as_it_was_made_at_any_pitch() {
        for start in [0.0, 0.6, -1.1] {
            let v = turned(&level(), [0.4, start]);
            let (yaw, down, moved) = camera_delta(&v, &turned(&v, [0.04, 0.01]));
            assert!((yaw - 0.04).abs() < 1e-5 && (down - 0.01).abs() < 1e-5, "{yaw} {down}");
            assert!(moved < 1e-6);
        }
    }

    #[test]
    fn slow_fade_drops_invisible_leads_and_keeps_visible_ones() {
        let at = |d: f64| slow_fade(d.to_radians());
        assert_eq!((at(0.0), at(1.0), at(4.0), at(90.0)), (0.0, 0.0, 1.0, 1.0));
        assert!((at(2.5) - 0.5).abs() < 1e-9);
    }

    #[test]
    fn the_limit_is_on_the_turn_not_on_each_axis() {
        let limit = 1.9f64.to_radians();
        assert_eq!(radial_clamp([0.01, 0.0], limit), [0.01, 0.0]);
        let t = radial_clamp([0.5, -0.5], limit);
        assert!(t[0].hypot(t[1]) < limit && t[0] > 0.0 && (t[0] + t[1]).abs() < 1e-12);
        assert_eq!(radial_clamp([f64::NAN, 0.0], limit), [0.0; 2]);
    }

    #[test]
    fn calibration_eases_in_and_out() {
        let mut a = Axis::default();
        let (mut last, mut steps) = (0.0, 0);
        for _ in 0..40 {
            a.observe(20.0, 0.02, 0.0);
            let w = a.weighted() / 0.001;
            assert!(w >= last - 1e-12 && w - last <= 0.35 + 1e-9);
            steps += usize::from(w > 0.0 && w < 0.95);
            last = w;
        }
        assert!(last > 0.99 && steps >= 4);
        for _ in 0..24 {
            a.observe(20.0, -0.02, 0.0);
            let w = a.weighted() / 0.001;
            assert!(w >= 0.5 * last - 1e-12);
            last = w;
        }
        assert!(last < 0.01);
    }

    #[test]
    fn the_titles_own_scale_is_used_at_once_and_followed() {
        let mut a = Axis::default();
        a.observe(10.0, 0.01, 0.001);
        assert!(a.weighted() > 0.0 && a.weighted() < 0.001);
        for _ in 0..20 {
            a.observe(10.0, 0.01, 0.001);
        }
        assert!((a.weighted() - 0.001).abs() < 1e-5);
        // Aiming down sights: half the scale, from this frame on.
        a.observe(10.0, 0.005, 0.0005);
        assert!(a.weighted() > 0.0004 && a.weighted() <= 0.0005);
    }

    /// Frames every 40 ms of a mouse at 1000 counts/s and `per_count`, each shown 60 ms after
    /// its input; the last frame's input, and when it is shown.
    fn pan(p: &mut Predictor, per_count: f64, counts_per_ms: i32) -> (Baseline, u64) {
        let mut view = level();
        let mut frame = Baseline::default();
        let mut now = MS;
        for n in 0..1060u64 {
            now += MS;
            p.push_mouse(now, counts_per_ms, 0);
            if n % 40 == 0 && n <= 1000 {
                let before = frame.mouse.0;
                frame = Baseline {
                    mouse: p.mouse(),
                    ns: now,
                    scale: [per_count as f32; 2],
                    mouse_read: true,
                    matched: true,
                    ..Default::default()
                };
                let counts = if n == 0 { 0 } else { frame.mouse.0 - before };
                view = turned(&view, [counts as f64 * per_count, 0.0]);
                p.observe(&view, frame, now, false);
            }
        }
        (frame, now)
    }

    #[test]
    fn mouse_turn_is_what_came_in_since_the_frames_input() {
        let mut p = Predictor::new();
        let (frame, now) = pan(&mut p, 0.0002, 1);
        let wide = Tuning { reach: 1.0, ..tuning() };
        let t = p.turn(&frame, [0.0; 2], 1.0, 0, now, &wide).turn;
        let left = (p.mouse().0 - frame.mouse.0) as f64 * 0.0002;
        assert!((t[0] - left).abs() < 0.02 * left && t[1] == 0.0, "{t:?} {left}");
        // Held to the reach at the default.
        let t = p.turn(&frame, [0.0; 2], 1.0, 0, now, &tuning()).turn;
        assert!(t[0] > 0.0 && t[0] < tuning().reach);
        // Too old to say anything.
        let late = frame.ns + MAX_AGE_NS;
        assert_eq!(p.turn(&frame, [0.0; 2], 1.0, 0, late, &wide), Turn::default());
    }

    #[test]
    fn a_generated_frame_stays_half_way_unless_the_player_turns() {
        let half = [0.004, 0.0];
        let wide = Tuning { reach: 1.0, ..tuning() };
        // Turned by the mouse: brought up to the frame's own camera, then on.
        let mut p = Predictor::new();
        let (frame, now) = pan(&mut p, 0.0002, 1);
        let real = p.turn(&frame, [0.0; 2], 1.0, 0, now, &wide).turn[0];
        let generated = p.turn(&frame, half, 1.0, 1, now, &wide).turn[0];
        assert!((generated - real - half[0]).abs() < 1e-4, "{generated} {real}");
        // Turned by the title alone: left as it is.
        let mut p = Predictor::new();
        let mut view = level();
        let mut frame = Baseline::default();
        for n in 1..20u64 {
            frame = Baseline { ns: n * 40 * MS, mouse_read: true, matched: true, ..frame };
            view = turned(&view, [0.02, 0.0]);
            p.observe(&view, frame, frame.ns, false);
        }
        let t = p.turn(&frame, half, 1.0, 1, frame.ns + 60 * MS, &wide).turn;
        assert_eq!(t, [0.0; 2]);
    }

    /// A stick held right turns the camera 0.02 a frame; `after` is the stick at the end.
    fn stick(after: f32) -> [f64; 2] {
        let mut p = Predictor::new();
        let mut view = level();
        let mut frame = Baseline::default();
        for n in 1..200u64 {
            p.push_stick(n * 8 * MS, 1.0, 0.0);
            if n % 5 == 0 {
                frame = Baseline { ns: n * 8 * MS, stick: p.stick_at(n * 8 * MS), ..frame };
                view = turned(&view, [0.02, 0.0]);
                p.observe(&view, frame, frame.ns, false);
            }
        }
        p.push_stick(200 * 8 * MS, after, 0.0);
        let wide = Tuning { reach: 1.0, ..tuning() };
        p.turn(&frame, [0.0; 2], 1.0, 0, frame.ns + 40 * MS, &wide).turn
    }

    #[test]
    fn stick_leads_by_the_cameras_own_rate_and_stops_with_it() {
        let t = stick(1.0);
        assert!((t[0] - 0.02).abs() < 0.001 && t[1] == 0.0, "{t:?}");
        assert_eq!(stick(0.0), [0.0; 2]);
        assert_eq!(stick(-1.0), [0.0; 2]);
    }

    #[test]
    fn a_cut_forgets_the_motion_not_the_scale() {
        let mut p = Predictor::new();
        let (frame, now) = pan(&mut p, 0.0002, 1);
        let scale = p.axes[0].weighted();
        assert!(scale > 0.0);
        // One frame whose camera was not found: the lead goes on.
        let view = p.prev.unwrap().0;
        let next = Baseline { matched: false, ns: frame.ns + 40 * MS, ..frame };
        p.observe(&view, next, now, false);
        assert!(p.turn(&next, [0.0; 2], 1.0, 0, now + 40 * MS, &tuning()).turn[0] > 0.0);
        // A cut.
        let next = Baseline { ns: next.ns + 40 * MS, ..next };
        p.observe(&level(), next, now, true);
        assert_eq!((p.cam_ns, p.cam_rate), (0, [0.0; 2]));
        assert_eq!(p.axes[0].weighted(), scale);
        assert_eq!(p.turn(&next, [0.0; 2], 1.0, 0, now, &tuning()), Turn::default());
    }
}
