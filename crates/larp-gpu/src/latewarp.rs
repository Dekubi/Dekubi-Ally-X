// Portions (the NGX Feature 15 Latewarp parameter contract and matrix-warp design) after
// chasmlol/reflex2-framewarp-reshade (v0.5.2), used under the MIT License:
//
// MIT License
//
// Copyright (c) 2026 chasmlol
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! NVIDIA Reflex 2 Frame Warp ("Latewarp") via NGX Feature ID 15 (`NVSDK_NGX_Feature_Reserved15`).
//!
//! Off by default (`LARP_FRAME_WARP=1` or the launcher toggle). Requires a user-supplied
//! `nvngx_latewarp.dll` placed in `dlss\` (or `LARP_DLSS_PATH`, or beside `larp.exe`); Dekubi
//! never ships NVIDIA DLLs.
//!
//! How it works:
//! - While active (and no frame generator is presenting — NVIDIA does not support Frame Warp
//!   simultaneously with Frame Generation), [`crate::dlssfg::dispatched`] copies the frame's
//!   depth buffer and captures its rendered `WorldToView` / `ViewToClip` matrices, and resets
//!   the late-mouse accumulator via [`on_camera_captured`].
//! - Raw mouse deltas (`WM_INPUT`) arrive asynchronously via [`add_mouse_delta`].
//! - Right before present (`crate::host::present`), [`record`] turns the rendered `WorldToView`
//!   matrix to where the player looks by then ([`predict`]: the mouse counts since the input the
//!   frame was made from, or the camera's own rate under a held stick), evaluates NGX Feature 15
//!   and copies the warped picture back to the swap chain back buffer.
//! - The picture gets a mirrored border for the warp first ([`margin`]): `LARP_FRAME_WARP_EDGE_PAD`
//!   pixels a side, default 96, 0 for none.
//! - Radians per mouse count come from the title's own look (`note_look_scale`), else from
//!   consecutive cameras and the counts between them, or are pinned with `LARP_FRAME_WARP_SCALE`.
//!   Sign overrides (`LARP_FRAME_WARP_INVERT_X`, `LARP_FRAME_WARP_INVERT_Y`), the greatest turn
//!   (`LARP_FRAME_WARP_MAX_DEG`, default 1.9 deg) and the stick's vertical part
//!   (`LARP_FRAME_WARP_PITCH`, 0 to 1, default 0) are also available for live RTX tuning.
//! - `LARP_FRAME_WARP_PREDICT=0` goes back to the plain counts-times-scale turn of 0.2.17 (up to
//!   12 deg by default, no border).

use std::ffi::{CStr, CString, c_void};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use crate::dlss::{Map, Params};
use crate::host::transition;
use crate::mvfg::{make_resource, texture_desc, write_format};

mod margin;
mod predict;

pub(crate) use predict::Baseline;
use predict::{Predictor, Tuning, camera_delta, position};

/// `NVSDK_NGX_Feature_Reserved15` (Frame Warp / Latewarp).
const LATEWARP_FEATURE: i32 = 15;

/// Default radians per raw mouse count matching `larp-hle::mousehook` (~0.086 deg/count).
const DEFAULT_RAD_PER_COUNT: f32 = 0.0015;
const MIN_RAD_PER_COUNT: f32 = 0.0001;
const MAX_RAD_PER_COUNT: f32 = 0.05;
const DEFAULT_MAX_DEG: f32 = 1.9;
/// The default without the prediction.
const PLAIN_MAX_DEG: f32 = 12.0;
/// A smaller turn (degrees) is not worth a warp.
const MIN_TURN_DEG: f64 = 0.02;
const DEFAULT_EDGE_PAD: u32 = 96;
/// Minimum consistent camera/mouse samples before auto-calibrated warp engages (`chasmlol` trust gate).
const TRUST_ON: u32 = 3;
const TRUST_MAX: u32 = 20;
/// Maximum total angular delta (radians, ~34 deg) allowed between rendered and target view.
const MAX_TOTAL_WARP_RAD: f32 = 0.6;

#[derive(Clone, Copy, Debug)]
struct Config {
    enabled_env: bool,
    with_fg: bool,
    manual_scale: Option<f32>,
    max_rad: f32,
    invert_x: bool,
    invert_y: bool,
    predict: bool,
    stick_pitch: f64,
    edge_pad: u32,
}

impl Config {
    fn parse(get: impl Fn(&str) -> Option<String>) -> Self {
        let flag = |name: &str| {
            get(name).is_some_and(|v| {
                matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "1" | "on" | "true" | "yes"
                )
            })
        };
        let not_off = |name: &str| {
            !get(name).is_some_and(|v| {
                matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "0" | "off" | "false" | "no"
                )
            })
        };
        let with_fg = not_off("LARP_FRAME_WARP_WITH_FG");
        let predict = not_off("LARP_FRAME_WARP_PREDICT");
        let manual_scale = get("LARP_FRAME_WARP_SCALE")
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(|v| v.clamp(MIN_RAD_PER_COUNT, MAX_RAD_PER_COUNT));
        let max_deg = get("LARP_FRAME_WARP_MAX_DEG")
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(if predict { DEFAULT_MAX_DEG } else { PLAIN_MAX_DEG })
            .clamp(0.5, 30.0);
        let stick_pitch = get("LARP_FRAME_WARP_PITCH")
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .map_or(0.0, |v| v.clamp(0.0, 1.0));
        // Whole blocks of 8, at most 256.
        let edge_pad = get("LARP_FRAME_WARP_EDGE_PAD")
            .and_then(|v| v.trim().parse::<u32>().ok())
            .map_or(if predict { DEFAULT_EDGE_PAD } else { 0 }, |v| {
                v.min(256).next_multiple_of(8)
            });
        Self {
            enabled_env: flag("LARP_FRAME_WARP"),
            with_fg,
            manual_scale,
            max_rad: max_deg.to_radians(),
            invert_x: flag("LARP_FRAME_WARP_INVERT_X"),
            invert_y: flag("LARP_FRAME_WARP_INVERT_Y"),
            predict,
            stick_pitch,
            edge_pad,
        }
    }
}

fn config() -> &'static Config {
    static CONFIG: OnceLock<Config> = OnceLock::new();
    CONFIG.get_or_init(|| Config::parse(|name| std::env::var(name).ok()))
}

static WANTED_OVERRIDE: AtomicU32 = AtomicU32::new(0); // 0 = env default, 1 = off, 2 = on
static BROKEN: AtomicBool = AtomicBool::new(false);
static DLL_CHECKED: OnceLock<Result<PathBuf, String>> = OnceLock::new();

/// Sets Frame Warp on or off at runtime (overrides `LARP_FRAME_WARP`).
pub fn set(on: bool) {
    WANTED_OVERRIDE.store(if on { 2 } else { 1 }, Relaxed);
}

/// Whether the user asked for Frame Warp (env var or runtime toggle).
#[inline]
pub fn wanted() -> bool {
    match WANTED_OVERRIDE.load(Relaxed) {
        1 => false,
        2 => true,
        _ => config().enabled_env,
    }
}

/// Whether Frame Warp should actively capture inputs and warp frames right now.
///
/// Works both standalone (`host::present`) and alongside `dlssfg` Frame Generation
/// (`dlssfg::show`, unless `LARP_FRAME_WARP_WITH_FG=0`). Only steps aside for external
/// swap-chain frame generators (`xefg` / Streamline `slfg`) whose generated frames bypass us.
#[inline]
pub(crate) fn active() -> bool {
    if !wanted() || BROKEN.load(Relaxed) {
        return false;
    }
    if crate::xefg::presents() || (crate::slfg::live() && crate::dlssfg::asked_count() != 0) {
        return false;
    }
    if crate::dlssfg::generated_each() != 0 && !config().with_fg {
        return false;
    }
    true
}

/// Whether the last frame came without an interface plane of its own.
static NO_INTERFACE_PLANE: AtomicBool = AtomicBool::new(false);

/// Whether this frame may be warped: without an interface plane of its own the
/// interface is in the picture and would turn with it. Such a frame's inputs
/// are dropped, so that no later frame is warped by them. (VODKA)
pub(crate) fn has_interface_plane(separate: bool) -> bool {
    NO_INTERFACE_PLANE.store(!separate, Relaxed);
    if !separate {
        let _ = crate::dlssfg::take_for_latewarp();
    }
    separate
}

/// Human-readable status for the overlay / diagnostics.
pub fn status() -> String {
    if !wanted() {
        return String::new();
    }
    if BROKEN.load(Relaxed) {
        if let Some(Err(why)) = DLL_CHECKED.get() {
            return why.clone();
        }
        return "Frame Warp unavailable (NGX 15 refused)".to_owned();
    }
    if !active() {
        return "Frame Warp paused while external Frame Generation is active".to_owned();
    }
    if NO_INTERFACE_PLANE.load(Relaxed) {
        return "Frame Warp paused: the interface is in the picture".to_owned();
    }
    if crate::dlssfg::generated_each() != 0 {
        return "Frame Warp active + Frame Gen (NGX 15)".to_owned();
    }
    "Frame Warp active (NGX 15)".to_owned()
}

/// Everything the prediction knows: the mouse and stick so far (never zeroed: each frame keeps
/// the input its camera was made from, [`Baseline`]) and the camera's motion.
static PREDICTOR: Mutex<Option<Predictor>> = Mutex::new(None);

fn predictor<T>(with: impl FnOnce(&mut Predictor) -> T) -> T {
    let mut held = PREDICTOR.lock().unwrap_or_else(|e| e.into_inner());
    with(held.get_or_insert_with(Predictor::new))
}

/// Nanoseconds since the first call, never 0.
fn now_ns() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_nanos() as u64 + 1
}

/// Records raw relative mouse counts from `WM_INPUT` (called from `larp-hle` mouse handler).
#[inline]
pub fn add_mouse_delta(dx: i32, dy: i32) {
    if (dx == 0 && dy == 0) || !wanted() {
        return;
    }
    let now = now_ns();
    predictor(|p| p.push_mouse(now, dx, dy));
}

/// The right stick as the title gets it (-1 to 1, up positive), and whether the player sits in
/// a vehicle (`larp-hle` gameinput, at each poll).
pub fn note_stick(x: f32, y: f32, vehicle: bool) {
    VEHICLE.store(vehicle, Relaxed);
    let now = now_ns();
    predictor(|p| p.push_stick(now, x, y));
}

static VEHICLE: AtomicBool = AtomicBool::new(false);
static FIRST_PERSON: AtomicBool = AtomicBool::new(false);

/// The first-person view is on (`larp-hle` firstperson).
pub fn set_first_person(on: bool) {
    FIRST_PERSON.store(on, Relaxed);
}

/// The title's own turn per mouse count (radians, right and down), as `f32` bits.
static LOOK_SCALE: AtomicU64 = AtomicU64::new(0);

/// How far the title turns its camera per mouse count now (`larp-hle` mousehook): radians to
/// the right and down, zoom and sensitivity in them.
pub fn note_look_scale(right: f32, down: f32) {
    let bits = u64::from(right.to_bits()) << 32 | u64::from(down.to_bits());
    LOOK_SCALE.store(bits, Relaxed);
    // Said after the look's read, of the same look: its camera is handed over later.
    if wanted()
        && let Some(read) = &mut look().read
    {
        read.scale = [right, down];
    }
}

/// The input as it is now.
fn input_now(mouse_read: bool) -> Baseline {
    let ns = now_ns();
    let bits = LOOK_SCALE.load(Relaxed);
    let (mouse, stick) = predictor(|p| (p.mouse(), p.stick_at(ns)));
    Baseline {
        mouse,
        stick,
        ns,
        scale: [f32::from_bits((bits >> 32) as u32), f32::from_bits(bits as u32)],
        mouse_read,
        matched: false,
        vehicle: VEHICLE.load(Relaxed),
    }
}

/// A camera the title handed to its renderer: its forward direction and the input it was made
/// from.
#[derive(Clone, Copy)]
struct Handed {
    forward: [f32; 3],
    input: Baseline,
}

/// The title's look: the input at its last read, and the last cameras handed over (a ring), to
/// find a dispatched frame's own.
struct Look {
    read: Option<Baseline>,
    handed: [Option<Handed>; 16],
    next: usize,
}

static LOOK: Mutex<Look> = Mutex::new(Look {
    read: None,
    handed: [None; 16],
    next: 0,
});

fn look() -> std::sync::MutexGuard<'static, Look> {
    LOOK.lock().unwrap_or_else(|e| e.into_inner())
}

fn note_look(mouse_read: bool) {
    if !wanted() {
        return;
    }
    let input = input_now(mouse_read);
    let mut look = look();
    if look.read.is_some_and(|r| r.mouse_read != mouse_read) {
        look.handed = [None; 16];
    }
    look.read = Some(input);
}

/// The title reads the mouse for its camera now (`larp-hle` mousehook): what came in up to
/// here is in the camera it makes; what comes later is the warp's to make up.
pub fn note_look_read() {
    note_look(true);
}

/// The title did not read the mouse for its camera (menu, radial wheel, mouse as right
/// stick): the mouse does not turn the cameras it hands over, and older ones are forgotten.
pub fn note_look_skipped() {
    note_look(false);
}

/// The title hands a camera looking along `forward` (world space) to its renderer
/// (`larp-hle` title camera hook).
pub fn note_handed_camera(forward: [f32; 3]) {
    if !wanted() {
        return;
    }
    let Some(forward) = normalize3(forward).filter(|f| f.iter().all(|v| v.is_finite())) else {
        return;
    };
    let mut look = look();
    let Some(input) = look.read else { return };
    if !input.mouse_read && !config().predict {
        return;
    }
    let at = look.next % look.handed.len();
    look.handed[at] = Some(Handed {
        forward,
        input: Baseline { matched: true, ..input },
    });
    look.next = look.next.wrapping_add(1);
}

/// The input a frame drawn with `from_world` was made from: that of the handed-over camera
/// looking the same way, else (no look hook, or no match) the input now.
pub(crate) fn baseline_for_view(from_world: &[[f32; 4]; 4]) -> Baseline {
    let fwd = [-from_world[0][2], -from_world[1][2], -from_world[2][2]];
    let (best, looked) = {
        let look = look();
        let mut best: Option<(f32, Baseline)> = None;
        // Oldest to newest, so on a tie (a camera standing still) the newest wins.
        let len = look.handed.len();
        for h in (0..len).filter_map(|k| look.handed[(look.next + k) % len].as_ref()) {
            let dot = dot3(h.forward, fwd);
            if best.is_none_or(|(b, _)| dot >= b) {
                best = Some((dot, h.input));
            }
        }
        (best, look.read)
    };
    // About 0.5 degrees: the same camera, not a neighbour of a turn.
    let found = best.filter(|(dot, _)| *dot > 0.99996).map(|(_, input)| input);
    count_match(found.is_some(), best.map(|(dot, _)| dot));
    // Without a look hook there is no telling whether the title takes the mouse: as before,
    // it does.
    found.unwrap_or_else(|| input_now(looked.is_none_or(|r| r.mouse_read)))
}

/// Says every 600 frames how many found the camera they were made from.
fn count_match(matched: bool, best_dot: Option<f32>) {
    /// Matched, with no camera handed over, with none close enough.
    static COUNTS: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
    let kind = match (matched, best_dot) {
        (true, _) => 0,
        (false, None) => 1,
        (false, Some(_)) => 2,
    };
    COUNTS[kind].fetch_add(1, Relaxed);
    if COUNTS.iter().map(|c| c.load(Relaxed)).sum::<u32>() >= 600 {
        let [matched, none_handed, none_close] = COUNTS.each_ref().map(|c| c.swap(0, Relaxed));
        tracing::info!(
            matched,
            none_handed,
            none_close,
            best_dot,
            "Frame Warp: of the last 600 frames, those matched to the camera the title made them from (their input baseline)"
        );
    }
}

struct Calibrator {
    prev_view: Option<[[f32; 4]; 4]>,
    prev_mouse: (i64, i64),
    /// Signed radians per raw mouse count (preserves axis sign from the title's camera).
    rad_per_count_x: f32,
    rad_per_count_y: f32,
    trust_x: u32,
    trust_y: u32,
}

impl Calibrator {
    const fn new() -> Self {
        Self {
            prev_view: None,
            prev_mouse: (0, 0),
            rad_per_count_x: DEFAULT_RAD_PER_COUNT,
            rad_per_count_y: DEFAULT_RAD_PER_COUNT,
            trust_x: 0,
            trust_y: 0,
        }
    }

    fn update_axis(rate: &mut f32, trust: &mut u32, d_angle: f32, d_counts: i64) {
        if d_counts.abs() < 4 || d_angle.abs() <= 1e-4 || d_angle.abs() >= 0.35 {
            return;
        }
        let raw = d_angle / (d_counts as f32);
        let mag = raw.abs().clamp(MIN_RAD_PER_COUNT, MAX_RAD_PER_COUNT);
        let est = mag.copysign(raw);
        if *trust == 0 {
            *rate = est;
            *trust = 1;
        } else if rate.signum() == est.signum() {
            *rate = *rate * 0.85 + est * 0.15;
            *trust = (*trust + 1).min(TRUST_MAX);
        } else {
            *trust = trust.saturating_sub(2);
            if *trust == 0 {
                *rate = est;
                *trust = 1;
            }
        }
    }

    /// Updates signed radians-per-count from the angular change between `prev_view` and `curr_view`
    /// divided by the cumulative mouse delta observed between them.
    fn update(&mut self, curr_view: [[f32; 4]; 4], curr_mouse: (i64, i64), reset: bool) {
        if reset {
            self.prev_view = Some(curr_view);
            self.prev_mouse = curr_mouse;
            return;
        }
        let dx = curr_mouse.0 - self.prev_mouse.0;
        let dy = curr_mouse.1 - self.prev_mouse.1;
        if let Some(prev) = self.prev_view {
            // In row-major WorldToView, columns 0, 1, 2 are world-space right, up, back.
            // Forward vector in world space is -col2.
            let prev_fwd = [-prev[0][2], -prev[1][2], -prev[2][2]];
            let curr_fwd = [-curr_view[0][2], -curr_view[1][2], -curr_view[2][2]];
            let prev_right = [prev[0][0], prev[1][0], prev[2][0]];
            let prev_up = [prev[0][1], prev[1][1], prev[2][1]];

            let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
            let fwd_dot = dot(prev_fwd, curr_fwd).clamp(-1.0, 1.0);
            // Only calibrate on small, smooth turns (camera did not cut).
            if fwd_dot > 0.85 {
                let d_yaw = dot(curr_fwd, prev_right).atan2(fwd_dot);
                let d_pitch = (-dot(curr_fwd, prev_up)).atan2(fwd_dot);
                Self::update_axis(&mut self.rad_per_count_x, &mut self.trust_x, d_yaw, dx);
                Self::update_axis(&mut self.rad_per_count_y, &mut self.trust_y, d_pitch, dy);
            }
        }
        self.prev_view = Some(curr_view);
        self.prev_mouse = curr_mouse;
    }

    fn scales(&self, cfg: &Config) -> Option<(f32, f32)> {
        if let Some(manual) = cfg.manual_scale {
            Some((manual, manual))
        } else if self.trust_x >= TRUST_ON || self.trust_y >= TRUST_ON {
            let sx = if self.trust_x >= TRUST_ON {
                self.rad_per_count_x
            } else {
                0.0
            };
            let sy = if self.trust_y >= TRUST_ON {
                self.rad_per_count_y
            } else {
                0.0
            };
            Some((sx, sy))
        } else {
            None
        }
    }
}

static CALIBRATOR: Mutex<Calibrator> = Mutex::new(Calibrator::new());

/// Called when a frame's camera is captured at upscaler dispatch (`dlssfg::dispatched`).
///
/// Feeds the prediction (or the plain turn's calibrator) with the frame's camera and its input.
pub(crate) fn on_camera_captured(from_world: [[f32; 4]; 4], input: Baseline, reset: bool) {
    if config().predict {
        let now = now_ns();
        predictor(|p| p.observe(&from_world, input, now, reset));
    } else if let Ok(mut cal) = CALIBRATOR.lock() {
        cal.update(from_world, input.mouse, reset);
    }
}

/// Multiplies two row-major 4x4 `f32` matrices (`a * b`).
fn mul4(a: &[[f32; 4]; 4], b: &[[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut out = [[0.0f32; 4]; 4];
    for i in 0..4 {
        for j in 0..4 {
            out[i][j] = a[i][0] * b[0][j]
                + a[i][1] * b[1][j]
                + a[i][2] * b[2][j]
                + a[i][3] * b[3][j];
        }
    }
    out
}

/// Builds a row-vector view-space rotation matrix for turning the camera right by `yaw` radians
/// and down by `pitch` radians (right-handed view space: `+X` right, `+Y` up, `-Z` forward).
///
/// A point straight ahead `(0, 0, -1)` moves left (`-X`) when turning right (`yaw > 0`), and
/// moves up (`+Y`) when looking down (`pitch > 0`).
pub(crate) fn view_rotation(yaw: f32, pitch: f32) -> [[f32; 4]; 4] {
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    let r_yaw = [
        [cy, 0.0, -sy, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [sy, 0.0, cy, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ];
    let r_pitch = [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, cp, sp, 0.0],
        [0.0, -sp, cp, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ];
    mul4(&r_yaw, &r_pitch)
}

/// Computes `targetWorldToView = renderedWorldToView * R_yaw * R_pitch` with clamped angles.
pub(crate) fn warp_world_to_view(
    rendered: [[f32; 4]; 4],
    yaw: f32,
    pitch: f32,
    max_rad: f32,
) -> [[f32; 4]; 4] {
    let yaw = yaw.clamp(-max_rad, max_rad);
    let pitch = pitch.clamp(-max_rad, max_rad);
    let rot = view_rotation(yaw, pitch);
    mul4(&rendered, &rot)
}

/// `view` turned in place by `[right, down]` radians: about the world's up (Z), as the title
/// turns, then about the camera's own right.
fn turned(view: &[[f32; 4]; 4], [right, down]: [f64; 2]) -> [[f32; 4]; 4] {
    // The world's up in camera space, and the turn about it (Rodrigues).
    let [x, y, z] = [view[2][0], view[2][1], view[2][2]];
    let (s, c) = (right as f32).sin_cos();
    let t = 1.0 - c;
    let yaw = [
        [c + x * x * t, x * y * t + z * s, x * z * t - y * s, 0.0],
        [x * y * t - z * s, c + y * y * t, y * z * t + x * s, 0.0],
        [x * z * t + y * s, y * z * t - x * s, c + z * z * t, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ];
    mul4(&mul4(view, &yaw), &view_rotation(0.0, down as f32))
}

fn normalize3(v: [f32; 3]) -> Option<[f32; 3]> {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len > 1e-6 {
        Some([v[0] / len, v[1] / len, v[2] / len])
    } else {
        None
    }
}

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Orthonormal interpolation between two row-major `WorldToView` matrices (`t` in `[0, 1]`),
/// matching `chasmlol/reflex2-framewarp-reshade`'s `partway(before.axes, frame.axes, t)` so
/// generated FG frames warp from their actual interpolated camera instead of frame N's camera.
pub(crate) fn interpolate_world_to_view(
    prev: [[f32; 4]; 4],
    curr: [[f32; 4]; 4],
    t: f32,
) -> Option<[[f32; 4]; 4]> {
    let t = t.clamp(0.0, 1.0);
    let lerp3 = |a: [f32; 3], b: [f32; 3]| {
        [
            a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t,
            a[2] + (b[2] - a[2]) * t,
        ]
    };
    let prev_back = [prev[0][2], prev[1][2], prev[2][2]];
    let curr_back = [curr[0][2], curr[1][2], curr[2][2]];
    if dot3(prev_back, curr_back) < 0.8 {
        return None; // Camera cut between frames; do not interpolate.
    }
    let back = normalize3(lerp3(prev_back, curr_back))?;
    let prev_up = [prev[0][1], prev[1][1], prev[2][1]];
    let curr_up = [curr[0][1], curr[1][1], curr[2][1]];
    let up_raw = lerp3(prev_up, curr_up);
    let right = normalize3(cross3(up_raw, back))?;
    let up = cross3(back, right);
    // Half-way between where the cameras are, not between their translations: those are the
    // position in each camera's own axes, and far from the world's origin their middle is
    // metres off once the camera turns.
    let (a, b) = (position(&prev), position(&curr));
    let at: [f64; 3] = std::array::from_fn(|i| a[i] + (b[i] - a[i]) * f64::from(t));
    let along = |axis: [f32; 3]| -(0..3).map(|i| at[i] * f64::from(axis[i])).sum::<f64>() as f32;
    Some([
        [right[0], up[0], back[0], 0.0],
        [right[1], up[1], back[1], 0.0],
        [right[2], up[2], back[2], 0.0],
        [along(right), along(up), along(back), 1.0],
    ])
}

/// Angular separation (radians) between the forward axes of two `WorldToView` matrices.
fn forward_angle(a: &[[f32; 4]; 4], b: &[[f32; 4]; 4]) -> f32 {
    let fa = [-a[0][2], -a[1][2], -a[2][2]];
    let fb = [-b[0][2], -b[1][2], -b[2][2]];
    dot3(fa, fb).clamp(-1.0, 1.0).acos()
}

fn flatten_m4(m: &[[f32; 4]; 4]) -> [f32; 16] {
    [
        m[0][0], m[0][1], m[0][2], m[0][3], m[1][0], m[1][1], m[1][2], m[1][3], m[2][0], m[2][1],
        m[2][2], m[2][3], m[3][0], m[3][1], m[3][2], m[3][3],
    ]
}

/// Parses Steam library root paths from a `libraryfolders.vdf` text file.
fn parse_steam_library_paths(vdf: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for line in vdf.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("\"path\"") else {
            continue;
        };
        let rest = rest.trim();
        if let Some(inner) = rest.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
            let unescaped = inner.replace("\\\\", "\\");
            if !unescaped.is_empty() {
                out.push(PathBuf::from(unescaped));
            }
        }
    }
    out
}

/// Searches the player's own local Steam libraries for an already-installed `nvngx_latewarp.dll`
/// (e.g., Cyberpunk 2077 or THE FINALS) and copies it into `dlss\` beside `larp.exe` before NGX
/// initializes, so Reflex 2 works automatically without redistributing NVIDIA binaries.
pub(crate) fn stage_from_steam_if_missing() {
    if find_latewarp_dll().is_ok() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(exe_dir) = exe.parent() else {
        return;
    };
    let dest_dir = crate::dlss::model_folder()
        .map(PathBuf::from)
        .unwrap_or_else(|| exe_dir.join("dlss"));
    let dest = dest_dir.join("nvngx_latewarp.dll");
    if dest.is_file() {
        return;
    }

    let mut steam_roots = vec![
        PathBuf::from(r"C:\Program Files (x86)\Steam"),
        PathBuf::from(r"C:\Program Files\Steam"),
    ];
    for base in steam_roots.clone() {
        let vdf = base.join("steamapps").join("libraryfolders.vdf");
        if let Ok(text) = std::fs::read_to_string(&vdf) {
            for lib in parse_steam_library_paths(&text) {
                if !steam_roots.contains(&lib) {
                    steam_roots.push(lib);
                }
            }
        }
    }

    const REL_CANDIDATES: [&str; 2] = [
        r"steamapps\common\Cyberpunk 2077\bin\x64\nvngx_latewarp.dll",
        r"steamapps\common\The Finals\Discovery\Binaries\Win64\nvngx_latewarp.dll",
    ];
    for root in &steam_roots {
        for rel in REL_CANDIDATES {
            let candidate = root.join(rel);
            if candidate.is_file() {
                if std::fs::create_dir_all(&dest_dir).is_ok()
                    && std::fs::copy(&candidate, &dest).is_ok()
                {
                    tracing::info!(
                        from = %candidate.display(),
                        to = %dest.display(),
                        "Frame Warp: staged local nvngx_latewarp.dll into dlss\\ for NGX"
                    );
                }
                return;
            }
        }
    }
}

/// Checks whether the user-supplied `nvngx_latewarp.dll` exists in NGX's search paths.
fn find_latewarp_dll() -> Result<PathBuf, String> {
    let mut searched = Vec::new();
    if let Some(folder) = crate::dlss::model_folder() {
        let p = PathBuf::from(&folder).join("nvngx_latewarp.dll");
        if p.is_file() {
            return Ok(p);
        }
        searched.push(p.display().to_string());
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let p = dir.join("nvngx_latewarp.dll");
        if p.is_file() {
            return Ok(p);
        }
        searched.push(p.display().to_string());
    }
    Err(format!(
        "nvngx_latewarp.dll not found (searched: {}); place it in dlss\\ beside larp.exe",
        if searched.is_empty() {
            "none".to_owned()
        } else {
            searched.join(", ")
        }
    ))
}

#[derive(Clone)]
struct Scratch {
    key: ([u32; 2], i32),
    read: ID3D12Resource,
    /// What the warp writes: made only where the picture gets no border ([`margin`]).
    write: Option<ID3D12Resource>,
    wide: Option<margin::Targets>,
}

const READ_REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
const WRITE_REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_COPY_SOURCE;

/// The textures in use, and replaced ones a list may still use.
static SCRATCH: Mutex<(Option<Scratch>, Vec<Scratch>)> = Mutex::new((None, Vec::new()));

/// The textures for a warp of `size`: with `layout` the bordered ones, else a plain output.
fn scratch(
    size: [u32; 2],
    format: DXGI_FORMAT,
    layout: Option<(&margin::Layout, &ID3D12Resource)>,
) -> Result<Scratch, String> {
    let mut slot = SCRATCH.lock().unwrap_or_else(|e| e.into_inner());
    let concrete = write_format(format);
    let key = (size, concrete.0);
    let held = slot.0.clone().filter(|s| s.key == key);
    let mut now = match held {
        Some(s) => s,
        None => Scratch {
            key,
            read: make_resource(
                &texture_desc(size, concrete, D3D12_RESOURCE_FLAG_NONE),
                READ_REST,
                "frame warp source",
            )?,
            write: None,
            wide: None,
        },
    };
    let mut replaced = slot.0.as_ref().is_some_and(|s| s.key != key);
    if let Some((layout, depth)) = layout {
        let made = margin::Targets::of(now.wide.as_ref(), layout, concrete, depth)?;
        replaced |= now.wide.as_ref().is_some_and(|w| !w.same_as(&made));
        now.wide = Some(made);
    } else if now.write.is_none() {
        now.write = Some(make_resource(
            &texture_desc(size, concrete, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS),
            WRITE_REST,
            "frame warp output",
        )?);
    }
    if let Some(old) = slot.0.replace(now.clone()).filter(|_| replaced) {
        slot.1.push(old);
        if slot.1.len() > 4 {
            slot.1.remove(0);
        }
    }
    Ok(now)
}

struct FeatureState {
    params: *mut Params,
    handle: *mut c_void,
    size: [u32; 2],
    frame_id: u32,
}

// SAFETY: NGX pointers are only ever accessed under `FEATURE` + `crate::dlss::lock()`.
unsafe impl Send for FeatureState {}

struct FgFrameState {
    curr: crate::dlssfg::LatewarpInputs,
    prev_view: Option<[[f32; 4]; 4]>,
}

static FEATURE: Mutex<Option<FeatureState>> = Mutex::new(None);
/// Features replaced for a new size: a list of the host's or of frame generation's own queue
/// may still use them, so they are released in [`before_resize`], once the card is idle.
static RETIRED: Mutex<Vec<FeatureState>> = Mutex::new(Vec::new());
static FG_FRAME: Mutex<Option<FgFrameState>> = Mutex::new(None);

/// Stashes the latest depth + camera snapshot for `dlssfg::show()` so both generated
/// and real frames can be warped while Frame Generation is active, keeping the previous
/// frame's view matrix to interpolate the source camera for generated frames.
pub(crate) fn set_fg_frame(inputs: crate::dlssfg::LatewarpInputs) {
    let mut guard = FG_FRAME.lock().unwrap_or_else(|e| e.into_inner());
    let prev_view = if inputs.reset {
        None
    } else {
        guard.as_ref().and_then(|s| s.curr.camera.map(|(v, _)| v))
    };
    *guard = Some(FgFrameState {
        curr: inputs,
        prev_view,
    });
}

fn set_subrect(map: &Map, key: &str, w: u32, h: u32) {
    let set = |suffix: &str, val: u32| {
        if let Ok(c) = CString::new(format!("{key}.Subrect.{suffix}")) {
            map.set_u32(&c, val);
        }
    };
    set("Base.X", 0);
    set("Base.Y", 0);
    set("Width", w);
    set("Height", h);
}

/// Releases the NGX Feature 15 handle before a swap chain resize (caller ensures GPU is idle).
pub(crate) fn before_resize() {
    *FG_FRAME.lock().unwrap_or_else(|e| e.into_inner()) = None;
    // No list holds the scratch textures any more: free them, not only the old sizes past four.
    *SCRATCH.lock().unwrap_or_else(|e| e.into_inner()) = (None, Vec::new());
    let mut guard = FEATURE.lock().unwrap_or_else(|e| e.into_inner());
    let mut retired = std::mem::take(&mut *RETIRED.lock().unwrap_or_else(|e| e.into_inner()));
    retired.extend(guard.take());
    let Some(ngx) = crate::dlss::ngx() else { return };
    let _lock = crate::dlss::lock();
    for state in retired {
        if !state.handle.is_null() {
            // SAFETY: handle created by `ngx.create`, GPU is idle before resize.
            unsafe { (ngx.release)(state.handle) };
        }
        if !state.params.is_null() {
            // SAFETY: params allocated by `ngx.allocate`.
            unsafe { (ngx.destroy)(state.params) };
        }
    }
}

/// Records NVIDIA Reflex 2 Frame Warp on `list` for `back` (`size`, `format`) in standalone mode.
///
/// Entry state of `back`: `D3D12_RESOURCE_STATE_COPY_SOURCE`.
/// Exit state of `back`: `D3D12_RESOURCE_STATE_COPY_DEST` if `true` is returned; unchanged if `false`.
pub(crate) fn record(
    list: &ID3D12GraphicsCommandList,
    back: &ID3D12Resource,
    format: DXGI_FORMAT,
    size: [u32; 2],
) -> bool {
    if !active() {
        return false;
    }
    let Some(inputs) = crate::dlssfg::take_for_latewarp() else {
        return false;
    };
    evaluate_inputs(list, back, format, size, &inputs, None)
}

/// Records NVIDIA Reflex 2 Frame Warp inside `dlssfg::show()` for both generated and real frames.
///
/// Follows `chasmlol/reflex2-framewarp-reshade` v0.5.2:
/// - Generated frame `place` of `total` warps from the interpolated camera
///   `interpolate_world_to_view(prev_view, curr_view, (place + 1) / total)` to the latest mouse aim.
/// - Real frames (`fg_slot = None`) warp from `curr_view` to the latest mouse aim.
/// - Both use monotonic cumulative mouse deltas (`current - frame.mouse`), avoiding async reset races.
pub(crate) fn record_for_fg(
    list: &ID3D12GraphicsCommandList,
    back: &ID3D12Resource,
    format: DXGI_FORMAT,
    size: [u32; 2],
    fg_slot: Option<(usize, usize)>,
) -> bool {
    if !active() {
        return false;
    }
    let (inputs, prev_view) = {
        let guard = FG_FRAME.lock().unwrap_or_else(|e| e.into_inner());
        let Some(src) = guard.as_ref() else {
            return false;
        };
        (
            crate::dlssfg::LatewarpInputs {
                depth: src.curr.depth.clone(),
                depth_size: src.curr.depth_size,
                depth_inverted: src.curr.depth_inverted,
                reset: src.curr.reset,
                camera: src.curr.camera,
                input: src.curr.input,
            },
            src.prev_view,
        )
    };
    let source_view = if let Some((place, total)) = fg_slot {
        let Some((curr_view, _)) = inputs.camera else {
            return false;
        };
        let Some(prev) = prev_view else {
            return false;
        };
        if total <= 1 {
            return false;
        }
        let t = (place + 1) as f32 / (total as f32);
        let Some(interp) = interpolate_world_to_view(prev, curr_view, t) else {
            return false;
        };
        Some((interp, place + 1))
    } else {
        None
    };
    evaluate_inputs(list, back, format, size, &inputs, source_view)
}

/// Where the camera should look for a frame shown now, if that is worth a warp. `generated`:
/// the half-way camera and the number (from 1) of a generated frame.
fn aim(
    inputs: &crate::dlssfg::LatewarpInputs,
    frame_view: &[[f32; 4]; 4],
    to_clip: &[[f32; 4]; 4],
    generated: Option<([[f32; 4]; 4], usize)>,
) -> Option<[[f32; 4]; 4]> {
    let cfg = config();
    let sign = |invert| if invert { -1.0 } else { 1.0 };
    let sign = [sign(cfg.invert_x), sign(cfg.invert_y)];
    if !cfg.predict {
        // Dispatched before Frame Warp was switched on.
        if inputs.input.ns == 0 {
            return None;
        }
        let mouse = predictor(|p| p.mouse());
        let (dx, dy) = (mouse.0 - inputs.input.mouse.0, mouse.1 - inputs.input.mouse.1);
        // The mouse has not moved since: nothing is warped.
        if (dx, dy) == (0, 0) {
            return None;
        }
        let (sx, sy) = CALIBRATOR.lock().ok()?.scales(cfg)?;
        let yaw = dx as f32 * sx * sign[0] as f32;
        let pitch = dy as f32 * sy * sign[1] as f32;
        let target = warp_world_to_view(*frame_view, yaw, pitch, cfg.max_rad);
        let rendered = generated.map_or(*frame_view, |(view, _)| view);
        return (forward_angle(&rendered, &target) < MAX_TOTAL_WARP_RAD).then_some(target);
    }
    let (rendered, slot) = generated.unwrap_or((*frame_view, 0));
    let behind = if slot == 0 {
        [0.0; 2]
    } else {
        let (right, down, _) = camera_delta(&rendered, frame_view);
        [right, down]
    };
    // The vertical field of view against about 54 degrees: zoomed in, the same turn shows more.
    let fov = 2.0 * (1.0 / f64::from(to_clip[1][1])).atan().abs();
    let zoom = (fov / 0.95).clamp(0.45, 1.0);
    let tuning = Tuning {
        reach: f64::from(cfg.max_rad),
        manual_scale: cfg.manual_scale.map(f64::from),
        sign,
        stick_pitch: cfg.stick_pitch,
        first_person: FIRST_PERSON.load(Relaxed),
    };
    let now = now_ns();
    let turn = predictor(|p| p.turn(&inputs.input, behind, zoom, slot, now, &tuning));
    let degrees = turn.turn[0].hypot(turn.turn[1]).to_degrees();
    let warped = degrees >= MIN_TURN_DEG;
    count_turn(warped, degrees, turn.age_ms);
    // In place: a generated frame keeps the position its picture was made at.
    warped.then(|| turned(&rendered, turn.turn))
}

/// Says every 600 shown frames how many were warped, and by how much.
fn count_turn(warped: bool, degrees: f64, age_ms: f64) {
    static SUMS: Mutex<(u32, u32, f64, f64)> = Mutex::new((0, 0, 0.0, 0.0));
    let mut sums = SUMS.lock().unwrap_or_else(|e| e.into_inner());
    sums.0 += 1;
    if warped {
        sums.1 += 1;
        sums.2 += degrees;
        sums.3 += age_ms;
    }
    if sums.0 >= 600 {
        let (shown, warped, degrees, age) = std::mem::take(&mut *sums);
        let mean = |sum: f64| sum / f64::from(warped.max(1));
        tracing::info!(
            shown,
            warped,
            mean_turn_deg = format_args!("{:.2}", mean(degrees)),
            mean_input_age_ms = format_args!("{:.0}", mean(age)),
            "Frame Warp: the last frames shown"
        );
    }
}

fn evaluate_inputs(
    list: &ID3D12GraphicsCommandList,
    back: &ID3D12Resource,
    format: DXGI_FORMAT,
    size: [u32; 2],
    inputs: &crate::dlssfg::LatewarpInputs,
    generated: Option<([[f32; 4]; 4], usize)>,
) -> bool {
    if inputs.reset {
        return false;
    }
    let Some((frame_view, view_to_clip)) = inputs.camera else {
        return false;
    };
    let rendered_view = generated.map_or(frame_view, |(view, _)| view);
    // Only the title's own frames are rendered frames; generated ones come with a source camera.
    // Counted before the skip below, so a later frame's FrameID is never one of an older frame.
    let rendered = generated.is_none();
    static RENDERED_ID: AtomicU32 = AtomicU32::new(0);
    let frame_id = if rendered {
        RENDERED_ID.fetch_add(1, Relaxed).wrapping_add(1)
    } else {
        RENDERED_ID.load(Relaxed)
    };
    let Some(target_view) = aim(inputs, &frame_view, &view_to_clip, generated) else {
        return false;
    };

    // Verify user-supplied `nvngx_latewarp.dll` once.
    if let Err(why) = DLL_CHECKED.get_or_init(find_latewarp_dll) {
        tracing::warn!("Frame Warp: {why}; staying off");
        BROKEN.store(true, Relaxed);
        return false;
    }

    let Some(ngx) = crate::dlss::ngx() else {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!("Frame Warp: NGX core is not initialized (NVIDIA RTX GPU required)");
        }
        BROKEN.store(true, Relaxed);
        return false;
    };

    let depth_size = if inputs.depth_size.contains(&0) {
        size
    } else {
        inputs.depth_size
    };
    // With a border where there is room and memory for one; a failure is not tried again.
    static NO_BORDER: AtomicBool = AtomicBool::new(false);
    let mut layout = (!NO_BORDER.load(Relaxed))
        .then(|| margin::Layout::new(size, depth_size, config().edge_pad))
        .flatten();
    let mut made = scratch(size, format, layout.as_ref().map(|l| (l, &inputs.depth)));
    if layout.is_some()
        && let Err(why) = &made
    {
        tracing::warn!("Frame Warp: no mirrored border: {why}");
        NO_BORDER.store(true, Relaxed);
        layout = None;
        made = scratch(size, format, None);
    }
    let scratch = match made {
        Ok(scratch) => scratch,
        Err(why) => {
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Relaxed) {
                tracing::warn!("Frame Warp: scratch textures failed: {why}");
            }
            return false;
        }
    };
    let read = &scratch.read;
    // What NGX gets: the picture, its depth, where to write, and their sizes.
    let bordered = layout.as_ref().zip(scratch.wide.as_ref());
    let (source, depth, write, size, depth_size) = match (&bordered, &scratch.write) {
        (Some((l, wide)), _) => (&wide.color, &wide.depth, &wide.out, l.wide(), l.wide_depth()),
        (None, Some(write)) => (read, &inputs.depth, write, size, depth_size),
        (None, None) => return false,
    };
    let view_to_clip = bordered.map_or(view_to_clip, |(l, _)| l.widen(view_to_clip));

    let mut guard = FEATURE.lock().unwrap_or_else(|e| e.into_inner());

    // Allocate params and create/recreate NGX Feature 15 for `size`.
    let needs_create = guard
        .as_ref()
        .is_none_or(|s| s.handle.is_null() || s.size != size);
    let _ngx_lock = crate::dlss::lock();
    if needs_create {
        // The old feature may still be in a list the card runs (the host's or frame
        // generation's own queue): keep it until `before_resize`, when the card is idle.
        if let Some(old) = guard.take() {
            RETIRED.lock().unwrap_or_else(|e| e.into_inner()).push(old);
        }
        let mut params = std::ptr::null_mut();
        // SAFETY: NGX export under `dlss::lock()`.
        let r = unsafe { (ngx.allocate)(&mut params) };
        if !crate::dlss::succeeded(r) || params.is_null() {
            tracing::warn!(
                "Frame Warp: NGX AllocateParameters failed ({})",
                crate::dlss::result_text(r)
            );
            BROKEN.store(true, Relaxed);
            return false;
        }
        let map = Map {
            params,
            layout: ngx.layout,
        };
        map.set_u32(c"Latewarp.Output.Width", size[0]);
        map.set_u32(c"Latewarp.Output.Height", size[1]);

        let mut handle = std::ptr::null_mut();
        // SAFETY: open D3D12 command list and valid params under `dlss::lock()`.
        let r = unsafe { (ngx.create)(list.as_raw(), LATEWARP_FEATURE, params, &mut handle) };
        if !crate::dlss::succeeded(r) || handle.is_null() {
            tracing::warn!(
                "Frame Warp: NGX CreateFeature(15) failed ({}); disabling Frame Warp",
                crate::dlss::result_text(r)
            );
            // SAFETY: params allocated above.
            unsafe { (ngx.destroy)(params) };
            BROKEN.store(true, Relaxed);
            return false;
        }
        tracing::info!(
            width = size[0],
            height = size[1],
            "Frame Warp: NGX Feature 15 created"
        );
        *guard = Some(FeatureState {
            params,
            handle,
            size,
            frame_id: 0,
        });
    }

    let state = guard.as_mut().expect("feature state initialized above");
    // One FrameID per rendered frame; its generated frames share it.
    state.frame_id = frame_id;

    // Prepare scratch input/output textures and copy back buffer -> `read`.
    // SAFETY: `list` is open; `back` enters in COPY_SOURCE; `read` rests in NON_PIXEL_SHADER_RESOURCE;
    // `write` rests in COPY_SOURCE; `inputs.depth` rests in NON_PIXEL_SHADER_RESOURCE.
    unsafe {
        list.ResourceBarrier(&[
            transition(read, READ_REST, D3D12_RESOURCE_STATE_COPY_DEST),
            transition(write, WRITE_REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
        ]);
        list.CopyResource(read, back);
        list.ResourceBarrier(&[transition(
            read,
            D3D12_RESOURCE_STATE_COPY_DEST,
            READ_REST,
        )]);
    }
    if let Some((layout, wide)) = bordered
        && let Err(why) = margin::fill(list, layout, read, &inputs.depth, wide)
    {
        // The next frame is warped without one.
        tracing::warn!("Frame Warp: no mirrored border: {why}");
        NO_BORDER.store(true, Relaxed);
        // SAFETY: as above; `write` goes back to its state of rest.
        unsafe {
            list.ResourceBarrier(&[transition(
                write,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                WRITE_REST,
            )]);
        }
        return false;
    }

    let map = Map {
        params: state.params,
        layout: ngx.layout,
    };

    let m_target_view = flatten_m4(&target_view);
    let m_target_clip = flatten_m4(&view_to_clip);
    let m_rendered_view = flatten_m4(&rendered_view);
    let m_rendered_clip = flatten_m4(&view_to_clip);

    map.set_resource(c"Latewarp.Backbuffer", std::ptr::null_mut());
    map.set_resource(c"Latewarp.HudlessColor", source.as_raw());
    map.set_resource(c"Latewarp.UIColorAlpha", std::ptr::null_mut());
    map.set_resource(c"Depth", depth.as_raw());
    map.set_resource(c"MotionVectors", std::ptr::null_mut());
    map.set_resource(c"Latewarp.NoWarpMask", std::ptr::null_mut());
    map.set_resource(c"Output", write.as_raw());

    set_subrect(&map, "Latewarp.HudlessColor", size[0], size[1]);
    set_subrect(&map, "Latewarp.Depth", depth_size[0], depth_size[1]);
    set_subrect(&map, "Latewarp.Output", size[0], size[1]);
    set_subrect(&map, "Latewarp.Backbuffer", size[0], size[1]);
    set_subrect(&map, "Latewarp.UIColorAlpha", size[0], size[1]);
    set_subrect(&map, "Latewarp.NoWarpMask", 0, 0);

    map.set_pointer(c"Latewarp.MatrixBuffer", std::ptr::null());
    map.set_pointer(
        c"Latewarp.WorldToViewMatrix",
        m_target_view.as_ptr().cast::<c_void>(),
    );
    map.set_pointer(
        c"Latewarp.ViewToClipMatrix",
        m_target_clip.as_ptr().cast::<c_void>(),
    );
    map.set_pointer(
        c"Latewarp.PrevRenderedWorldToViewMatrix",
        m_rendered_view.as_ptr().cast::<c_void>(),
    );
    map.set_pointer(
        c"Latewarp.PrevRenderedViewToClipMatrix",
        m_rendered_clip.as_ptr().cast::<c_void>(),
    );

    map.set_u32(c"Latewarp.DepthInverted", u32::from(inputs.depth_inverted));
    map.set_u32(c"Latewarp.EvalFlags", 0);
    map.set_u32(c"Latewarp.UsePremultiplyUIAlpha", 0);
    map.set_u32(c"Latewarp.IsRenderedFrame", u32::from(rendered));
    map.set_u32(c"Latewarp.FrameID", state.frame_id);

    // Keep CSstr import used even if all literals are `c"..."`.
    let _: &CStr = c"Latewarp.FrameID";

    // SAFETY: `list` is open, resources are in required states, matrices remain live across the call.
    let eval_result = unsafe {
        (ngx.evaluate)(
            list.as_raw(),
            state.handle,
            state.params,
            std::ptr::null(),
        )
    };

    if !crate::dlss::succeeded(eval_result) {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!(
                "Frame Warp: NGX EvaluateFeature failed ({})",
                crate::dlss::result_text(eval_result)
            );
        }
        // Restore `write` to its resting state; leave `back` untouched in COPY_SOURCE.
        unsafe {
            list.ResourceBarrier(&[transition(
                write,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                WRITE_REST,
            )]);
        }
        return false;
    }

    // Copy warped result back into swap chain back buffer.
    // SAFETY: transitions `write` -> COPY_SOURCE and `back` -> COPY_DEST, then copies.
    unsafe {
        list.ResourceBarrier(&[
            transition(write, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, WRITE_REST),
            transition(
                back,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
                D3D12_RESOURCE_STATE_COPY_DEST,
            ),
        ]);
        match bordered {
            Some((layout, wide)) => margin::cut(list, layout, wide, back),
            None => list.CopyResource(back, write),
        }
    }

    static LOGGED_FIRST: AtomicBool = AtomicBool::new(false);
    if !LOGGED_FIRST.swap(true, Relaxed) {
        tracing::info!(
            width = size[0],
            height = size[1],
            depth_inverted = inputs.depth_inverted,
            border = layout.map_or(0, |l| l.pad),
            predict = config().predict,
            "Frame Warp: first warped frame evaluated (NGX 15)"
        );
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn handed_camera_gives_its_input() {
        set(true);
        let view = view_rotation(0.3, -0.1);
        let fwd = [-view[0][2], -view[1][2], -view[2][2]];
        add_mouse_delta(100, 0);
        note_look_read();
        note_look_scale(0.0015, 0.002);
        let read = predictor(|p| p.mouse());
        note_handed_camera(fwd.map(|v| v * 2.0));
        add_mouse_delta(60, 0);
        let found = baseline_for_view(&view);
        assert!(found.matched && found.mouse_read);
        assert_eq!((found.mouse, found.scale), (read, [0.0015, 0.002]));
        let other = baseline_for_view(&view_rotation(1.2, 0.0));
        assert!(!other.matched && other.mouse.0 == read.0 + 60);
        // The mouse is not the camera's any more: no old camera is matched.
        note_look_skipped();
        let menu = baseline_for_view(&view);
        assert!(!menu.matched && !menu.mouse_read);
        WANTED_OVERRIDE.store(0, Relaxed);
    }

    #[test]
    fn interpolated_camera_is_half_way_far_from_the_origin() {
        let place = |view: [[f32; 4]; 4], at: [f64; 3]| {
            let mut view = view;
            for j in 0..3 {
                view[3][j] = -(0..3).map(|i| at[i] * f64::from(view[i][j])).sum::<f64>() as f32;
            }
            view
        };
        let prev = place(identity(), [3000.0, 20.0, 4000.0]);
        let curr = place(view_rotation(0.08, 0.0), [3001.0, 20.0, 4000.0]);
        let mid = position(&interpolate_world_to_view(prev, curr, 0.5).unwrap());
        for (is, want) in mid.into_iter().zip([3000.5, 20.0, 4000.0]) {
            assert!((is - want).abs() < 0.01, "{mid:?}");
        }
    }

    fn identity() -> [[f32; 4]; 4] {
        [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ]
    }

    fn transform_vec3(v: [f32; 3], m: &[[f32; 4]; 4]) -> [f32; 3] {
        [
            v[0] * m[0][0] + v[1] * m[1][0] + v[2] * m[2][0],
            v[0] * m[0][1] + v[1] * m[1][1] + v[2] * m[2][1],
            v[0] * m[0][2] + v[1] * m[1][2] + v[2] * m[2][2],
        ]
    }

    #[test]
    fn view_rotation_zero_is_identity() {
        let r = view_rotation(0.0, 0.0);
        let id = identity();
        for i in 0..4 {
            for j in 0..4 {
                assert!((r[i][j] - id[i][j]).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn view_rotation_signs_and_orthonormality() {
        let yaw = 0.1f32;
        let pitch = 0.05f32;
        let r_yaw = view_rotation(yaw, 0.0);
        // Turning camera right (+yaw): forward (0, 0, -1) moves left (-X).
        let fwd_after_yaw = transform_vec3([0.0, 0.0, -1.0], &r_yaw);
        assert!(fwd_after_yaw[0] < -0.09 && fwd_after_yaw[2] < -0.99);

        let r_pitch = view_rotation(0.0, pitch);
        // Looking camera down (+pitch): forward (0, 0, -1) moves up (+Y).
        let fwd_after_pitch = transform_vec3([0.0, 0.0, -1.0], &r_pitch);
        assert!(fwd_after_pitch[1] > 0.04 && fwd_after_pitch[2] < -0.99);

        // Combined rotation remains orthonormal.
        let r = view_rotation(yaw, pitch);
        for i in 0..3 {
            let len_sq = r[i][0] * r[i][0] + r[i][1] * r[i][1] + r[i][2] * r[i][2];
            assert!((len_sq - 1.0).abs() < 1e-5);
            for j in (i + 1)..3 {
                let dot = r[i][0] * r[j][0] + r[i][1] * r[j][1] + r[i][2] * r[j][2];
                assert!(dot.abs() < 1e-5);
            }
        }
    }

    #[test]
    fn warp_clamps_extreme_angles() {
        let max_rad = 10.0f32.to_radians();
        let clamped = warp_world_to_view(identity(), 1.5, -1.5, max_rad);
        let expected = view_rotation(max_rad, -max_rad);
        for i in 0..4 {
            for j in 0..4 {
                assert!((clamped[i][j] - expected[i][j]).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn calibrator_converges_toward_true_signed_sensitivity() {
        let mut cal = Calibrator::new();
        let cfg = Config::parse(|_| None);
        assert!(cal.scales(&cfg).is_none(), "should not warp before trust gate");

        let true_scale_x = -0.004f32;
        let true_scale_y = 0.003f32;
        let mut view = identity();
        let mut mx = 0i64;
        let mut my = 0i64;
        cal.update(view, (mx, my), true);
        for _ in 0..30 {
            let dx = 20i64;
            let dy = 10i64;
            mx += dx;
            my += dy;
            view = warp_world_to_view(
                view,
                dx as f32 * true_scale_x,
                dy as f32 * true_scale_y,
                0.5,
            );
            cal.update(view, (mx, my), false);
        }
        let (sx, sy) = cal.scales(&cfg).expect("calibrator should be trusted");
        assert!(
            (sx - true_scale_x).abs() < 0.0005,
            "rad_per_count_x={sx} expected {true_scale_x}"
        );
        assert!(
            (sy - true_scale_y).abs() < 0.0005,
            "rad_per_count_y={sy} expected {true_scale_y}"
        );
    }

    #[test]
    fn interpolate_world_to_view_halfway_is_midpoint() {
        let prev = identity();
        let curr = warp_world_to_view(prev, 0.2, 0.0, 0.5);
        let mid = interpolate_world_to_view(prev, curr, 0.5).expect("smooth turn interpolates");
        let expected = warp_world_to_view(prev, 0.1, 0.0, 0.5);
        for i in 0..3 {
            for j in 0..3 {
                assert!(
                    (mid[i][j] - expected[i][j]).abs() < 1e-3,
                    "mid[{i}][{j}]={} expected={}",
                    mid[i][j],
                    expected[i][j]
                );
            }
        }
        // Camera cut (> ~36 deg) returns None.
        let cut = warp_world_to_view(prev, 1.2, 0.0, 1.5);
        assert!(interpolate_world_to_view(prev, cut, 0.5).is_none());
    }

    #[test]
    fn config_defaults_and_overrides() {
        let empty: HashMap<&str, &str> = HashMap::new();
        let c = Config::parse(|k| empty.get(k).map(|v| (*v).to_owned()));
        assert!(!c.enabled_env);
        assert!(c.manual_scale.is_none());
        assert!(!c.invert_x);
        assert!(!c.invert_y);
        assert!((c.max_rad - DEFAULT_MAX_DEG.to_radians()).abs() < 1e-6);
        assert!(c.predict && c.with_fg && c.edge_pad == 96 && c.stick_pitch == 0.0);
        let plain = Config::parse(|k| (k == "LARP_FRAME_WARP_PREDICT").then(|| "0".to_owned()));
        assert!(!plain.predict && plain.edge_pad == 0 && (plain.max_rad - PLAIN_MAX_DEG.to_radians()).abs() < 1e-6);
        let pad = |v: &str| {
            Config::parse(|k| (k == "LARP_FRAME_WARP_EDGE_PAD").then(|| v.to_owned())).edge_pad
        };
        assert_eq!([pad("0"), pad("50"), pad("9999"), pad("x")], [0, 56, 256, 96]);

        let mut env = HashMap::new();
        env.insert("LARP_FRAME_WARP", "1");
        env.insert("LARP_FRAME_WARP_SCALE", "0.0035");
        env.insert("LARP_FRAME_WARP_MAX_DEG", "8");
        env.insert("LARP_FRAME_WARP_INVERT_X", "yes");
        let c2 = Config::parse(|k| env.get(k).map(|v| (*v).to_owned()));
        assert!(c2.enabled_env);
        assert_eq!(c2.manual_scale, Some(0.0035));
        assert!(c2.invert_x);
        assert!(!c2.invert_y);
        assert!((c2.max_rad - 8.0f32.to_radians()).abs() < 1e-6);
    }

    #[test]
    fn steam_library_vdf_parses_escaped_paths() {
        let vdf = r#"
"libraryfolders"
{
    "0"
    {
        "path"		"C:\\Program Files (x86)\\Steam"
    }
    "1"
    {
        "path"		"D:\\SteamLibrary"
    }
}
"#;
        let libs = parse_steam_library_paths(vdf);
        assert_eq!(
            libs,
            vec![
                PathBuf::from(r"C:\Program Files (x86)\Steam"),
                PathBuf::from(r"D:\SteamLibrary"),
            ]
        );
    }
}
