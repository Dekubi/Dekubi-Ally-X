//! Proactive age-tiered VRAM trim policy rules: 5-tier pressure curve,
//! downward hysteresis, precise byte goal, candidate selection, and thrash
//! backoff (`stretch`).
//!
//! Adapted from Kelvaroq's `card_budget/trim/rules.rs` (GPL-3.0-or-later),
//! via Larp More Better Moonshot. Applied to released mips on the existing worker,
//! with zero-work `Calm` gating below target so large-VRAM GPUs with headroom
//! incur zero steady-state eviction work, and per-tier byte goals across all
//! active pressure tiers.

/// 5-tier VRAM pressure curve over card VRAM usage vs effective OS budget.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
enum Tier {
    /// `< 70%` of budget (below target: `goal == 0`, zero work).
    #[default]
    Calm = 0,
    /// `>= 70%` of budget: trim items untouched for `60 s`.
    Steady,
    /// `>= 80%` of budget: trim items untouched for `20 s`.
    Warm,
    /// `>= 88%` of budget: trim items untouched for `5 s`.
    Critical,
    /// `>= 100%` of budget (or draining back to target): trim items untouched
    /// for `2 s`, bypassing thrash backoff.
    Over,
}

impl Tier {
    fn name(self) -> &'static str {
        match self {
            Tier::Calm => "calm",
            Tier::Steady => "steady",
            Tier::Warm => "warm",
            Tier::Critical => "critical",
            Tier::Over => "over-budget",
        }
    }

    /// Entry percentage threshold of effective budget.
    const fn entry(self) -> u64 {
        match self {
            Tier::Calm => 0,
            Tier::Steady => 70,
            Tier::Warm => 80,
            Tier::Critical => 88,
            Tier::Over => 100,
        }
    }

    /// Per-pass age threshold, per-pass eviction caps, and tick cadence.
    const fn pass(self) -> Pass {
        const MB: u64 = 1 << 20;
        match self {
            Tier::Calm => Pass {
                idle_ms: 300_000,
                idle_frames: 9_000,
                most: 4,
                most_bytes: 64 * MB,
                every: 4,
            },
            Tier::Steady => Pass {
                idle_ms: 60_000,
                idle_frames: 1_800,
                most: 8,
                most_bytes: 64 * MB,
                every: 4,
            },
            Tier::Warm => Pass {
                idle_ms: 20_000,
                idle_frames: 600,
                most: 16,
                most_bytes: 128 * MB,
                every: 2,
            },
            Tier::Critical => Pass {
                idle_ms: 5_000,
                idle_frames: 150,
                most: 32,
                most_bytes: 256 * MB,
                every: 1,
            },
            Tier::Over => Pass {
                idle_ms: 2_000,
                idle_frames: 60,
                most: 64,
                most_bytes: 512 * MB,
                every: 1,
            },
        }
    }
}

/// Downward hysteresis margin in percentage points so boundary noise never
/// chatters between adjacent tiers.
const GAP: u64 = 4;

/// Background worker park interval in milliseconds.
const TICK_MS: u64 = 250;

/// Per-tier pass parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Pass {
    idle_ms: u64,
    idle_frames: u64,
    most: usize,
    most_bytes: u64,
    every: u32,
}

/// Instantaneous VRAM load sample evaluated by [`tier`] and [`goal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Load {
    used: u64,
    budget: u64,
}

impl Load {
    /// Percentage of effective budget currently in use (`0..=u64::MAX`).
    fn used_pct(&self) -> u64 {
        if self.budget == 0 {
            return 0;
        }
        (u128::from(self.used).saturating_mul(100) / u128::from(self.budget)) as u64
    }

    /// Card memory target matching `cardmem::Figures::target()`.
    fn target(&self) -> u64 {
        self.budget
            .saturating_sub((self.budget / 16).max(160 << 20))
    }
}

#[inline]
fn pct_bytes(budget: u64, pct: u64) -> u64 {
    (u128::from(budget).saturating_mul(u128::from(pct)) / 100) as u64
}

/// Computes the next pressure tier with clean downward hysteresis.
fn tier(load: &Load, was: Tier) -> Tier {
    if load.budget == 0 {
        return Tier::Calm;
    }
    let target = load.target();
    if load.used >= load.budget || (was == Tier::Over && load.used > target) {
        return Tier::Over;
    }
    let pct = load.used_pct();
    let reached = [Tier::Critical, Tier::Warm, Tier::Steady]
        .into_iter()
        .find(|t| pct >= t.entry())
        .unwrap_or(Tier::Calm);
    let held = was.min(Tier::Critical);
    if reached < held && pct.saturating_add(GAP) >= held.entry() {
        held
    } else {
        reached
    }
}

/// Computes how many bytes a trim pass should reclaim to bring usage back to
/// the tier's hysteresis target line.
///
/// In `Tier::Calm` below target (e.g., 16-32 GB GPUs with ample headroom),
/// returns `0` so the trimmer performs zero candidate scans and zero evictions.
fn goal(load: &Load, tier: Tier) -> u64 {
    if load.budget == 0 || tier == Tier::Calm {
        return 0;
    }
    let line = |pct: u64| load.used.saturating_sub(pct_bytes(load.budget, pct));
    let target = load.target();
    match tier {
        Tier::Calm => 0,
        Tier::Steady | Tier::Warm | Tier::Critical => line(tier.entry().saturating_sub(GAP)),
        Tier::Over => load
            .used
            .saturating_sub(target)
            .max(line(Tier::Critical.entry().saturating_sub(GAP))),
    }
}

/// Maximum thrash-backoff idle multiplier (`1x -> 2x -> 4x`).
const STRETCH_MOST: u64 = 4;
/// A re-creation within this window after eviction counts as `back_soon`.
const SOON_MS: u64 = 30_000;
/// Rolling window (in seconds) over which `let_go` vs `back_soon` is evaluated.
const WINDOW_S: u64 = 10;
/// Quiet seconds without `back_soon` events before `stretch` decays by half.
const EASE_S: u64 = 30;

/// Updates the thrash-backoff multiplier (`1x -> 2x -> 4x`) from rolling
/// window counts and quiet seconds. Returns `(next_stretch, eased_down)`.
fn stretch(was: u64, let_go: u64, back: u64, quiet_s: u64) -> (u64, bool) {
    let was = was.clamp(1, STRETCH_MOST);
    if back >= 4 && back.saturating_mul(4) >= let_go {
        ((was.saturating_mul(2)).min(STRETCH_MOST), false)
    } else if quiet_s >= EASE_S && was > 1 {
        ((was / 2).max(1), true)
    } else {
        (was, false)
    }
}


use super::{Name, Store};
use std::collections::VecDeque;
use std::sync::Arc;

pub(super) fn enabled() -> bool {
    static ACTIVE: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        crate::startup::var("LARP_VRAM_TRIM").is_ok_and(|v| {
            matches!(v.trim().to_ascii_lowercase().as_str(), "on" | "true" | "1" | "yes")
        })
    });
    *ACTIVE
}

#[derive(Default)]
pub(super) struct Policy {
    tier: Tier,
    next: u64,
    recent: VecDeque<(Name, u64)>,
    dropped: u64,
    returned: u64,
    last_back: u64,
    window: u64,
    factor: u64,
}

impl Policy {
    // Called only on insertion, never a lookup hit. Keep names, not host textures.
    pub(super) fn inserted(&mut self, name: Name, now: u64) -> bool {
        if let Some(i) = self.recent.iter().position(|&(n, _)| n == name)
            && let Some((_, when)) = self.recent.remove(i)
            && now.saturating_sub(when) <= SOON_MS
        {
            self.returned += 1;
            self.last_back = now;
            return true;
        }
        false
    }

    fn sample(&mut self, now: u64, load: Load) -> Option<(Pass, u64, u64, u64)> {
        if now < self.next { return None; }
        let next = tier(&load, self.tier);
        if next != self.tier {
            tracing::debug!(tier = next.name(), "kept mip trim pressure");
            self.tier = next;
        }
        let pass = next.pass();
        self.next = now.saturating_add(TICK_MS * u64::from(pass.every));
        if now.saturating_sub(self.window) >= WINDOW_S * 1000 {
            let quiet = now.saturating_sub(self.last_back) / 1000;
            let (factor, eased) = stretch(self.factor, self.dropped, self.returned, quiet);
            self.factor = factor;
            if eased { self.last_back = now; }
            self.window = now;
            self.dropped = 0;
            self.returned = 0;
        }
        let bytes = goal(&load, next).min(pass.most_bytes);
        if bytes == 0 { return None; }
        let factor = self.factor.max(1);
        let floor = if next == Tier::Over { 5000 } else { 10000 };
        Some((pass, bytes, (pass.idle_ms * factor).max(floor), pass.idle_frames * factor))
    }
}

impl Store {
    // The worker already holds the store exclusively. The release tick is
    // the generation token, independent of the game frame. Never touch an
    // aliased handle or initiate a texture allocation during this pass.
    pub(super) fn pressure_sweep(&mut self, frame: u64, now: u64, figures: crate::cardmem::Figures) {
        let load = Load { budget: figures.budget, used: figures.used };
        let Some((pass, bytes, ms, frames)) = self.policy.sample(now, load) else { return };
        let pending = self.going.iter().fold(0u64, |n, &(_, _, b)| n.saturating_add(b));
        let mut left = bytes.saturating_sub(pending);
        if left == 0 || self.kept.is_empty() { return; }
        let (protect_ms, protect_frames) = if self.policy.tier == Tier::Over {
            (15_000, 450)
        } else {
            (60_000, 1_800)
        };
        let mut candidates = Vec::new();
        // Bound the lock hold even when almost every texture has an outstanding lease.
        for (&tick, &name) in self.kept.iter().take(256) {
            let Some(s) = self.by_name.get(&name) else { continue };
            let age = now.saturating_sub(s.idle_since_ms);
            let gap = frame.saturating_sub(s.idle_frame);
            if age < ms { break; }
            if gap < frames || (s.remade && (age < protect_ms || gap < protect_frames))
                || s.users != 0 || s.since != tick || s.bytes == 0 || Arc::strong_count(&s.hosted) != 1
            {
                continue;
            }
            candidates.push((s.idle_since_ms, std::cmp::Reverse(s.bytes), tick, name));
        }
        candidates.sort_unstable_by_key(|&(when, size, tick, _)| (when, size, tick));
        for (_, size, tick, name) in candidates.into_iter().take(pass.most) {
            if size.0 > left { continue; }
            self.kept.remove(&tick);
            if let Some(n) = self.drop_named(frame, name) {
                left -= n;
                self.policy.dropped += 1;
                if self.policy.recent.len() == 512 { self.policy.recent.pop_front(); }
                self.policy.recent.push_back((name, now));
            }
            if left == 0 { break; }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pressure_hysteresis_and_remake_backoff() {
        let at = |n: u64| Load { used: n << 20, budget: 100u64 << 20 };
        assert_eq!(tier(&Load { used: 1, budget: 0 }, Tier::Over), Tier::Calm);
        assert_eq!(tier(&at(69u64), Tier::Calm), Tier::Calm);
        assert_eq!(tier(&at(70), Tier::Calm), Tier::Steady);
        assert_eq!(tier(&at(80), Tier::Steady), Tier::Warm);
        assert_eq!(tier(&at(88), Tier::Warm), Tier::Critical);
        assert_eq!(tier(&at(85), Tier::Critical), Tier::Critical);
        assert_eq!(tier(&at(83), Tier::Critical), Tier::Warm);
        assert_eq!(tier(&at(100), Tier::Warm), Tier::Over);
        assert_eq!(stretch(1, 16, 4, 0), (2, false));
        assert_eq!(stretch(2, 16, 4, 0), (4, false));
        assert_eq!(stretch(4, 16, 0, 30), (2, true));
    }
}
