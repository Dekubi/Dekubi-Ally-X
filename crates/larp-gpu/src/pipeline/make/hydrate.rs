//! Adapted from Larp More Better 0.9.0 Moonshot (GPL-3.0-or-later).
//! One bounded pass on an existing below-normal gameplay worker. Idle
//! claims are outside the compile count so phase drains never wait for them.

use super::super::blobs;
use super::*;

const MAX_ATTEMPTS: usize = 2048;
const BLOB_BYTES: usize = 384 << 20;
pub(super) const GAP: Duration = Duration::from_millis(8);
const RETRY: Duration = Duration::from_millis(500);

fn enabled(ram: Option<u64>, setting: Option<&str>) -> bool {
    ram.is_some_and(|gib| gib > 32) && asked_for(setting)
}

fn asked_for(setting: Option<&str>) -> bool {
    setting.is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "on" | "true" | "yes" | "gameplay"
        )
    })
}

fn idle() -> bool {
    !bulk_building()
        && crate::queue::presented() >= 3600
        && WAITING.load(Ordering::Relaxed) == 0
        && DONE_WAITERS.load(Ordering::Relaxed) == 0
        && making_now() == 0
}

fn room() -> bool {
    let card = crate::cardmem::fresh_figures();
    prediction_room(avail_memory_headroom(), card)
        && card.is_some_and(|f| f.target().saturating_sub(f.used) >= 1 << 30)
}

fn eligible(p: &Pending) -> bool {
    p.base.is_none()
        && !p.computes()
        && p.warmed.load(Ordering::Relaxed)
        && p.asked.load(Ordering::Relaxed) == u64::MAX
        && p.made.get().is_none()
        && p.queue_state.load(Ordering::Relaxed) == NOT_QUEUED
        && !p.shaders.iter().any(|s| left_out_on_amd(&s.hash))
}

pub(super) struct Pass {
    candidates: Option<Vec<Arc<Pending>>>,
    next: Instant,
    bytes: usize,
    kept: usize,
}

impl Pass {
    pub(super) fn new() -> Option<Self> {
        if !enabled(
            total_ram_gib(),
            std::env::var("LARP_PSO_IDLE_HYDRATE").ok().as_deref(),
        ) || super::super::inline_v2::graphics()
        {
            return None;
        }
        Some(Self {
            candidates: None,
            next: Instant::now() + RETRY,
            bytes: BLOB_BYTES,
            kept: 0,
        })
    }

    pub(super) fn delay(&self) -> Option<Duration> {
        if self.bytes == 0 || self.candidates.as_ref().is_some_and(Vec::is_empty) {
            return None;
        }
        Some(self.next.saturating_duration_since(Instant::now()))
    }

    // No queue lock while sampling pressure, snapshotting or sorting.
    pub(super) fn candidate(&mut self) -> Option<Arc<Pending>> {
        self.next = Instant::now() + RETRY;
        if !idle() || !room() {
            return None;
        }
        if self.candidates.is_none() {
            let mut entries: Vec<_> = {
                let shared = SHARED.try_lock().ok()?;
                shared
                    .iter()
                    .flat_map(|m| m.values())
                    .filter(|p| eligible(p))
                    .cloned()
                    .collect()
            };
            // A pipeline can be promoted concurrently. Snapshot its priority
            // once so comparison order remains consistent during selection.
            let mut ranked: Vec<_> = entries.drain(..).map(|p| {
                let rank = (p.preload_tier() != TIER_NONE, p.shaders.iter().any(|s| s.stage == "mesh"));
                (rank, p)
            }).collect();
            let compare = |(a, p): &((bool, bool), Arc<Pending>), (b, q): &((bool, bool), Arc<Pending>)| {
                a.cmp(b).then_with(|| p.key.cmp(&q.key))
            };
            if ranked.len() > MAX_ATTEMPTS {
                let first = ranked.len() - MAX_ATTEMPTS;
                ranked.select_nth_unstable_by(first, compare);
                ranked.drain(..first);
            }
            ranked.sort_unstable_by(compare);
            entries.extend(ranked.into_iter().map(|(_, p)| p));
            tracing::info!(
                candidates = entries.len(),
                "pipelines: idle cached graphics pass"
            );
            self.candidates = Some(entries);
            return None;
        }
        self.next = Instant::now() + GAP;
        self.candidates.as_mut()?.pop()
    }

    pub(super) fn claim(_queue: &mut Queue, p: &Pending) -> bool {
        if !idle() || !eligible(p) {
            return false;
        }
        p.queue_state.store(MAKING, Ordering::Relaxed);
        true
    }

    pub(super) fn make(&mut self, p: &Pending) {
        let began = Instant::now();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if !idle() || !room() {
                return None;
            }
            let name = super::super::manifest::expected(&p.key)?;
            blobs::cached_only(&name, &mut self.bytes, idle, || {
                HostPipeline::new(&p.shaders, p.graphics.as_deref(), false)
            })
        }));
        forget_described();
        if result.is_err() || began.elapsed() >= Duration::from_millis(50) {
            self.bytes = 0;
            tracing::warn!(key=%p.key, elapsed_ms=?began.elapsed().as_millis(), "pipelines: stopped slow or failed idle pass");
        }
        self.next = Instant::now() + GAP;
        if let Ok(Some(made)) = result {
            if p.drawn.enabled {
                index_pipeline_name(&made.name);
            }
            KEPT_FOR_DRAWS.fetch_add(1, Ordering::Relaxed);
            let _ = p.made.set(Some(made));
            std::sync::atomic::fence(Ordering::SeqCst);
            notify_done();
            self.kept += 1;
            if self.kept.is_power_of_two() {
                tracing::info!(kept = self.kept, "pipelines: hydrated cached graphics");
            }
        } else if !p.release_if_unasked() {
            // Demand arrived during the probe. It owns the ordinary build,
            // with all normal fallbacks restored. No idle miss is terminal.
            p.make_with(|p| p.make(false));
        } else {
            notify_done();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opt_in_requires_known_large_ram() {
        for ram in [None, Some(16), Some(32)] {
            assert!(!enabled(ram, Some("1")));
        }
        for value in [None, Some("0"), Some("auto")] {
            assert!(!enabled(Some(64), value));
        }
        assert!(enabled(Some(64), Some("gameplay")));
    }
}
