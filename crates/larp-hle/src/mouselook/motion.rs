//! Optional camera filter and local timing diagnostics adapted from Larp More
//! Better 0.9.0 Moonshot, mousehook.rs (GPL-3.0-or-later). The native look
//! still owns timing and shares a single filtered result across blending cameras.

use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Off,
    Auto,
    Fixed(f32),
}

impl Mode {
    fn parse(text: &str) -> Self {
        match text.trim().to_ascii_lowercase().as_str() {
            "auto" | "on" | "1" => Self::Auto,
            s => s.parse::<f32>().ok().filter(|a| (0.35..0.999).contains(a))
                .map_or(Self::Off, Self::Fixed),
        }
    }
}

static MODE: LazyLock<Mode> = LazyLock::new(|| Mode::parse(&std::env::var("LARP_MOUSE_SMOOTH").unwrap_or_default()));
static DIAG: LazyLock<bool> = LazyLock::new(|| {
    std::env::var("LARP_MOUSE_DIAG").is_ok_and(|v| v.trim() == "1")
});
static PACKETS: AtomicU64 = AtomicU64::new(0);

pub(super) fn note_packets(count: u32) {
    if *DIAG {
        PACKETS.fetch_add(u64::from(count), Ordering::Relaxed);
    }
}

#[derive(Default)]
struct Filter {
    carry: [f32; 2],
    emitted: [f32; 2],
}

impl Filter {
    fn apply(&mut self, counts: [f32; 2], dt_us: u64, mode: Mode) -> [f32; 2] {
        if mode == Mode::Off && self.carry == [0.0; 2] {
            self.emitted = counts;
            return counts;
        }
        let alpha = match mode {
            Mode::Off => 1.0,
            Mode::Fixed(a) => a,
            Mode::Auto => {
                let speed = counts[0].hypot(counts[1]) * 1e6 / dt_us.clamp(1000, 100_000) as f32;
                0.78 + 0.22 * ((speed - 350.0) / 550.0).clamp(0.0, 1.0)
            }
        };
        for (i, raw) in counts.into_iter().enumerate() {
            let total = raw + self.carry[i];
            // Stop, reversal and fast flicks finish any pending movement now.
            let step = if raw == 0.0 || raw * self.emitted[i] < 0.0 || total * self.emitted[i] < 0.0 {
                total
            } else {
                total * alpha
            };
            self.carry[i] = total - step;
            self.emitted[i] = step;
        }
        self.emitted
    }
}

#[derive(Default)]
pub(super) struct Latch {
    block: usize,
    at: u64,
    ms: u32,
    filter: Filter,
    stats: Stats,
}

impl Latch {
    pub(super) fn clear(&mut self) {
        self.block = 0;
        self.at = 0;
        self.ms = 0;
        self.filter = Filter::default();
    }

    pub(super) fn shared(&self, block: usize, now: u64, ms: u32) -> Option<[f32; 2]> {
        super::share_latched(self.block, block, self.at, now, self.ms, ms).then_some(self.filter.emitted)
    }

    pub(super) fn consume(&mut self, block: usize, now: u64, ms: u32, raw: [i32; 2]) -> [f32; 2] {
        let dt = now.saturating_sub(self.at);
        if dt > super::STALE_US {
            self.filter = Filter::default();
        }
        (self.block, self.at, self.ms) = (block, now, ms);
        // Frame Warp advances its watermark in raw counts, with no filter delay.
        let mode = if *MODE != Mode::Off && !larp_gpu::framewarp::active() { *MODE } else { Mode::Off };
        self.filter.apply([raw[0] as f32, raw[1] as f32], dt, mode)
    }

    pub(super) fn record(&mut self, now: u64, dx: Option<i32>) -> Option<Stats> {
        if !*DIAG {
            return None;
        }
        self.stats.note(now, now.saturating_sub(self.at), dx)
    }
}

#[derive(Default)]
pub(super) struct Stats {
    start: u64,
    calls: u64,
    shared: u64,
    zero_x: u64,
    peak_x: u32,
    samples: u64,
    sum: u64,
    min: u64,
    max: u64,
}

impl Stats {
    fn note(&mut self, now: u64, dt: u64, dx: Option<i32>) -> Option<Self> {
        if self.calls == 0 {
            self.start = now;
        }
        self.calls += 1;
        if let Some(x) = dx {
            self.zero_x += u64::from(x == 0);
            self.peak_x = self.peak_x.max(x.unsigned_abs());
            if dt > 0 && dt < super::MINIGAME_LOCK_US {
                self.min = if self.samples == 0 { dt } else { self.min.min(dt) };
                self.max = self.max.max(dt);
                self.sum += dt;
                self.samples += 1;
            }
        } else {
            self.shared += 1;
        }
        (now.saturating_sub(self.start) >= 2_000_000).then(|| std::mem::take(self))
    }

    // Called after releasing the camera lock. No packet stream or button history.
    pub(super) fn log(self) {
        tracing::info!(
            physical_packets = PACKETS.swap(0, Ordering::Relaxed), calls = self.calls, blend_hits = self.shared,
            zero_dx = self.zero_x, max_abs_dx = self.peak_x, min_us = self.min,
            mean_us = self.sum / self.samples.max(1), max_us = self.max, requested_smoothing = ?*MODE,
            "mouse camera timing"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoothing_is_opt_in_and_conserves_counts_across_ticks() {
        for value in ["", "off", "NaN", "0.34", "1.25", "raw"] {
            assert_eq!(Mode::parse(value), Mode::Off);
        }
        for mode in [Mode::Auto, Mode::parse("0.35"), Mode::Off] {
            let mut filter = Filter::default();
            let mut total = [0.0; 2];
            for raw in [[1., 1.], [2., 0.], [-1., 1.], [0., 0.]] {
                let out = filter.apply(raw, 16_000, mode);
                total[0] += out[0];
                total[1] += out[1];
            }
            assert_eq!(filter.carry, [0.; 2]);
            assert!((total[0] - 2.).abs() < 1e-5 && (total[1] - 2.).abs() < 1e-5);
        }
        let mut filter = Filter::default();
        assert_eq!(filter.apply([50., 0.], 10_000, Mode::Auto), [50., 0.]);
        assert!(filter.apply([1., 0.], 10_000, Mode::Auto)[0] < 1.);
        assert!(filter.apply([-1., 0.], 10_000, Mode::Auto)[0] < 0.);
        assert_eq!(filter.carry, [0.; 2]);
    }

    #[test]
    fn a_blended_camera_does_not_count_as_another_tick() {
        let mut stats = Stats::default();
        assert!(stats.note(0, 8000, Some(2)).is_none());
        assert!(stats.note(5, 5, None).is_none());
        let report = stats.note(2_000_000, 12000, Some(0)).unwrap();
        assert_eq!((report.calls, report.shared, report.zero_x), (3, 1, 1));
        assert_eq!((report.samples, report.sum, report.min, report.max), (2, 20_000, 8000, 12000));
        assert_eq!(stats.calls, 0);
    }
}
