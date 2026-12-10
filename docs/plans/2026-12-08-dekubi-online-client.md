# Dekubi Online — in-game client (Dekubi-Larp 0.2.3)

Server: `https://dekubi-online.dekubi-ally.workers.dev` (`tools/dekubi-online-cf`, protocol at the
top of `src/index.ts`). SunshineMenu stays; both can be loaded, ours is off unless asked.

## Facts checked in this build (2026-12-08)
- Game-thread entry: `title_hooks::title_settings_hook` -> `title_cheats::update_point()` on the
  update thread; installed by default (`DEKUBI_SETTINGS_HOOK`), seen working with storymenu.dll loaded
  (play log 1796689103: "settings update calls ours first", "all game functions verified").
- Byte-verified game functions already in `title_cheats.rs`: `PLAYER_PED`, `PLAYER_WORLD_POS`,
  `ENTITY_SET_WORLD_POS`, `VEH_SET_WORLD_POS`, `PED_CREATION_DESC_INIT` + `PED_SPAWN_NPC_ENTITY` +
  `PED_ADD_TO_WORLD` (NPC spawner), `ENTITY_DELETE_DEFERRED`, invincibility / frozen flag, model lookup.
- No TLS / WebSocket crate in the workspace. Use WinHTTP's WebSocket API through `windows-sys`
  (feature `Win32_Networking_WinHttp`): system TLS, no new dependency.

## Stages (each: build + test + one two-PC run before the next)
1. **Network layer** `crates/larp-hle/src/online.rs`: one background thread; WinHTTP WSS connect to
   `/host` or `/join`; send queue (latest state only), receive into per-player snapshot buffers;
   reconnect never automatic (player re-joins). Unit tests for the codec; live test against the Worker.
2. **Local state** on `update_point`: read own ped position/heading (+ vehicle when in one) at 20–30 Hz
   into the send slot. State payload v1 (little-endian): `pos f32x3, vel f32x3, heading f32, flags u16,
   model u32` (34 bytes).
3. **Remote players**: on 0x86 spawn a frozen, invincible NPC ped of the sender's model near them; each
   update interpolate between snapshots (80 ms behind, extrapolate <= 120 ms) and set its world position;
   on 0x87 / leave delete it. Bound: <= 7 spawned peds, all deleted on leave/exit.
4. **UI**: F5 Mod Menu "Online" section (`larp-gpu` cheats feed): Host (public/private, room name),
   Join by code, public room list (`GET /rooms` via the same thread), nickname, players + ping, Leave.
   Settings `DEKUBI_ONLINE_NICK` / `DEKUBI_ONLINE_SERVER` in the F1 settings file; never in zips.
5. **Animations** (owner asked 2026-12-08): locomotion from velocity (idle/walk/run/sprint), flags for
   aim/shoot/jump/ragdoll/dead; drive the remote ped's own task/move state, not teleports.
6. **Vehicles + host world state**: vehicle model/position/rotation/steer/speed, remote driver warped in;
   host-authoritative time of day and weather.
7. **Shared events**: gunshots/explosion effects, spawned cars/props.
8. **Host-owned NPCs and traffic (research)**: each client's game runs its own population and AI. Plan:
   host owns the peds/vehicles near any player and streams them (id, model, transform, velocity, task
   flags, <= ~40 entities, delta-encoded at 10 Hz); clients suppress their own population near players
   and show proxies of the host's; AI runs only on the host. Needs the population/spawn controls found
   and byte-verified first, and two-PC tests. Bandwidth/free-plan check before shipping (Cloudflare
   100k requests/day: entity sync at 10 Hz batched into the 30 Hz host state, one message per tick).

## Safety rules
- Off until the player hosts or joins; no socket before that.
- Every received payload length-checked and range-checked (finite floats, world bounds) before any game
  call; nothing from the network is ever used as an address or model pointer, only as a model *hash*
  looked up through `MODEL_LOOKUP` (unknown -> default ped).
- No personal data sent: nickname only (player-chosen).
