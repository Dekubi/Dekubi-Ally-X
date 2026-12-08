//! Dekubi Online, game side (a child of `title_cheats`, on the game's update
//! thread): sends the player's position, facing and model; shows each remote
//! player as a frozen, invincible NPC ped moved between received positions.
//! Network side: `crate::online`. Plan: `docs/plans/2026-12-08-dekubi-online-client.md`.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::*;

/// State payload v1: position `[f32; 3]`, forward `[f32; 2]`, model hash `u64` (little-endian).
const PAYLOAD_LEN: usize = 28;
/// Remote players are shown this far in the past, between two received states.
const BEHIND: Duration = Duration::from_millis(100);
/// Farthest a remote player may be shown from the origin (rejects garbage).
const WORLD_LIMIT: f32 = 100_000.0;
const RETRY: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PlayerState {
    pub pos: [f32; 3],
    pub fwd: [f32; 2],
    pub model: u64,
}

pub(super) fn encode(s: &PlayerState) -> [u8; PAYLOAD_LEN] {
    let mut b = [0u8; PAYLOAD_LEN];
    let f = [s.pos[0], s.pos[1], s.pos[2], s.fwd[0], s.fwd[1]];
    for (i, v) in f.iter().enumerate() {
        b[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    b[20..28].copy_from_slice(&s.model.to_le_bytes());
    b
}

/// Decodes and checks a received state: finite, inside the world, a unit-ish forward.
pub(super) fn decode(b: &[u8]) -> Option<PlayerState> {
    if b.len() != PAYLOAD_LEN {
        return None;
    }
    let f = |i: usize| f32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap());
    let s = PlayerState {
        pos: [f(0), f(1), f(2)],
        fwd: [f(3), f(4)],
        model: u64::from_le_bytes(b[20..28].try_into().unwrap()),
    };
    let ok = s.pos.iter().all(|v| v.is_finite() && v.abs() < WORLD_LIMIT)
        && s.fwd.iter().all(|v| v.is_finite() && v.abs() <= 1.5);
    ok.then_some(s)
}

/// The state to show at `at` from timestamped states (oldest first): linear
/// between the two around it, else the newest.
pub(super) fn sample(states: &[(Instant, PlayerState)], at: Instant) -> Option<PlayerState> {
    let i = states.iter().position(|(t, _)| *t > at);
    match i {
        Some(0) | None => states.last().map(|(_, s)| *s),
        Some(i) => {
            let ((t0, a), (t1, b)) = (states[i - 1], states[i]);
            let span = t1.duration_since(t0).as_secs_f32();
            let k = if span > 0.0 { (at.duration_since(t0).as_secs_f32() / span).clamp(0.0, 1.0) } else { 1.0 };
            let lerp = |x: f32, y: f32| x + (y - x) * k;
            Some(PlayerState {
                pos: [lerp(a.pos[0], b.pos[0]), lerp(a.pos[1], b.pos[1]), lerp(a.pos[2], b.pos[2])],
                fwd: [lerp(a.fwd[0], b.fwd[0]), lerp(a.fwd[1], b.fwd[1])],
                model: b.model,
            })
        }
    }
}

/// A remote player's ped: its entity id (0 until spawned) and when to try again.
struct Proxy {
    entity: u32,
    model: u64,
    next_try: Instant,
}

static PROXIES: Mutex<Option<HashMap<u8, Proxy>>> = Mutex::new(None);

/// Logs when the reason our state is not sent changes ("" = sent again): once per change, not per frame.
fn not_sent(why: &'static str) {
    static LAST: Mutex<&str> = Mutex::new("");
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if *last != why {
        if why.is_empty() {
            tracing::info!("online: sending our position");
        } else {
            tracing::info!("online: our position is not sent: {why}");
        }
        *last = why;
    }
}

/// One update: send ours, place theirs. Does nothing outside a session.
pub(super) fn tick() {
    let base = BASE.load(Relaxed);
    let mut proxies = PROXIES.lock().unwrap_or_else(|e| e.into_inner());
    let Some(status) = crate::online::status().filter(|_| base != 0) else {
        if let Some(all) = proxies.take() {
            for p in all.values() {
                delete(base, p.entity);
            }
        }
        return;
    };
    // Only on a build whose game functions were byte-checked (the ped spawner among them).
    let spawner_ok = ALLOWED.get().is_some_and(|a| a.iter().any(|(c, ok)| matches!(c, Cheat::SpawnPed { .. }) && ok.is_ok()));
    let ped = peek(base + PLAYER_PED, 8).unwrap_or(0) as usize;
    if !spawner_ok || ped == 0 {
        not_sent(if spawner_ok { "no player in the world yet" } else { "game functions not verified" });
        return;
    }
    let mut pos = [0.0f32; 4];
    type GetPos = unsafe extern "system" fn(*mut [f32; 4]);
    // SAFETY: verified `PLAYER_WORLD_POS`, writing four floats.
    unsafe { game::<GetPos>(base, PLAYER_WORLD_POS)(&mut pos) };
    let fwd = [0x50, 0x54].map(|o| peek(ped + o, 4).map_or(0.0, |v| f32::from_bits(v as u32)));
    let model = peek(ped + 0x20, 8).filter(|&p| p != 0).and_then(|info| peek(info as usize + 0x60, 8)).unwrap_or(0);
    let mine = PlayerState { pos: [pos[0], pos[1], pos[2]], fwd, model };
    if decode(&encode(&mine)).is_some() {
        crate::online::set_local(&encode(&mine));
        not_sent("");
    } else {
        not_sent("the position read is not a world position");
    }

    let proxies = proxies.get_or_insert_with(HashMap::new);
    proxies.retain(|id, p| {
        let keep = status.players.contains_key(id);
        if !keep {
            delete(base, p.entity);
        }
        keep
    });
    let now = Instant::now();
    for (&id, remote) in &status.players {
        let states: Vec<(Instant, PlayerState)> = remote.states.iter().filter_map(|(t, b)| Some((*t, decode(b)?))).collect();
        let Some(s) = sample(&states, now.checked_sub(BEHIND).unwrap_or(now)) else { continue };
        let p = proxies.entry(id).or_insert(Proxy { entity: 0, model: 0, next_try: now });
        type ToEntity = unsafe extern "system" fn(u32) -> usize;
        // SAFETY: verified `RESOLVE_ENTITY_ID`; 0 for an id that is gone.
        let entity = if p.entity != 0 { unsafe { game::<ToEntity>(base, RESOLVE_ENTITY_ID)(p.entity) } } else { 0 };
        if entity == 0 || p.model != s.model {
            if now < p.next_try {
                continue;
            }
            p.next_try = now + RETRY;
            delete(base, p.entity);
            p.entity = 0;
            match spawn_ped(base, ped, s.model, Some((s.pos, s.fwd))) {
                Ok((_, new_id)) if new_id != 0 => {
                    p.entity = new_id;
                    p.model = s.model;
                    // SAFETY: as above, the id just made.
                    let e = unsafe { game::<ToEntity>(base, RESOLVE_ENTITY_ID)(new_id) };
                    if e != 0 {
                        set_entity_full_godmode(base, e, true);
                        // Frozen: its own AI and physics leave it where we put it.
                        if let Some(flags) = peek(e + ENTITY_FROZEN_BYTE, 1) {
                            // SAFETY: the ped's flag byte, as the Free-Cam freeze writes it.
                            unsafe { std::ptr::write_volatile((e + ENTITY_FROZEN_BYTE) as *mut u8, flags as u8 | 1) };
                        }
                    }
                }
                Ok(_) => {}
                Err(why) => tracing::debug!(id, why, "dekubi online: remote player not shown yet"),
            }
            continue;
        }
        warp_entity_clean(base, entity, false, s.pos[0], s.pos[1], s.pos[2]);
    }
}

fn delete(base: usize, id: u32) {
    if id == 0 || base == 0 {
        return;
    }
    // SAFETY: verified `RESOLVE_ENTITY_ID` / `ENTITY_DELETE_DEFERRED`, on the update thread.
    let e = unsafe { game::<EntityToComponent>(base, RESOLVE_ENTITY_ID)(id) };
    if e != 0 {
        unsafe { game::<Entity>(base, ENTITY_DELETE_DEFERRED)(e) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_round_trips_and_garbage_is_refused() {
        let s = PlayerState { pos: [1.5, -2.0, 30.25], fwd: [0.0, 1.0], model: 0x1234_5678_9abc };
        assert_eq!(decode(&encode(&s)), Some(s));
        let mut bad = encode(&s);
        bad[0..4].copy_from_slice(&f32::NAN.to_le_bytes());
        assert_eq!(decode(&bad), None);
        bad[0..4].copy_from_slice(&1e9f32.to_le_bytes());
        assert_eq!(decode(&bad), None);
        assert_eq!(decode(&encode(&s)[..27]), None);
    }

    #[test]
    fn sample_interpolates_between_states() {
        let t = Instant::now();
        let st = |x: f32| PlayerState { pos: [x, 0.0, 0.0], fwd: [0.0, 1.0], model: 1 };
        let states = [(t, st(0.0)), (t + Duration::from_millis(100), st(10.0))];
        assert_eq!(sample(&states, t + Duration::from_millis(50)).unwrap().pos[0], 5.0);
        assert_eq!(sample(&states, t + Duration::from_millis(500)).unwrap().pos[0], 10.0);
        assert_eq!(sample(&[], t), None);
    }
}
