# Architectural Plan: Dekubi Online (Native Multiplayer) Alongside SunshineMenu-Larp

**Target:** `Dekubi-Ally-X-merge` (v0.1.45+, after Priority 0 `title_settings.rs` `update_hook` & Priority 0.5 `texheap`/`heapfeed`)
**Coexistence Rule:** Keep `SunshineMenu-Larp` (`DEKUBI_MOD_DLL` / `storymenu.dll`) 100% intact and untouched. In `F5 -> MULTIPLAYER`, the player chooses between **`Dekubi Online (Native)`** and **`SunshineMenu (Larp)`** (mutually exclusive at runtime; separate UDP ports `40001` vs `40000`).

---

## Why Native Dekubi Online?
`SunshineMenu` (`storymenu.dll`) is great for cross-fork play with `Larp` users, but it is a closed DLL with basic ghost-ped syncing (no locomotion/animation blending, no velocity dead-reckoning, no world-entity sync, and raw host-PC UDP that breaks behind CGNAT).

`Dekubi-Ally-X-merge` **already has** byte-verified game-thread access in `crates/ally-hle/src/title_cheats.rs` (`PLAYER_PED`, `PLAYER_VEHICLE`, `ENTITY_ID`, ped/vehicle spawners, weather, time of day, teleport, health). Once Priority 0's `title_settings.rs` `update_hook` is ported, Dekubi X can run native Rust multiplayer logic safely on the game's update thread every frame with zero extra DLL injection.

---

## Architecture (3 Components)

### 1. Transport & Relay Server (Fixes Ping, CGNAT & Zero Port-Forwarding)
- **Protocol:** Raw **UDP** (default port `40001`, never colliding with SunshineMenu's `40000`) with compact binary packets (`<= 128 bytes` per player tick, 30 Hz), sequence numbers (drop stale/out-of-order packets instead of TCP head-of-line rubber-banding), and RTT ping/jitter measurement.
- **Two Connection Modes:**
  1. **Direct P2P UDP:** Host opens `40001` (with optional UPnP) for lowest possible LAN/direct ping.
  2. **Dekubi Relay + Web Lobby (Recommended for internet play):**
     - A tiny standalone **Rust UDP relay binary** (`tools/dekubi-relay/`, ~250 lines) deployed on a nearby low-latency VPS / Fly.io / Oracle Free Tier node (raw UDP on port `40001` + lightweight HTTP/JSON API: `GET /rooms` returning active **public** rooms with name, code, `players/8`, host nickname, and region; private rooms stay hidden and joinable only by code).
     - Optional **Web Lobby UI** (static page / Cloudflare Pages) talking to the relay's HTTP API (`GET /rooms`) so friends can browse public lobbies, create a 6-character room code (e.g. `DEK-4829`), see active rooms/ping, and click **Copy Room Code** → paste into `F5 -> MULTIPLAYER -> Join Room`.
     - Zero router port-forwarding, works behind CGNAT & mobile hotspots, and keeps raw UDP latency (no WebSocket TCP rubber-banding).

### 2. Smooth Movement, Animations & Vehicles (Client: `crates/ally-hle/src/multiplayer.rs`)
- **30 Hz Player State Packet (`PlayerState`):**
  - `player_id: u8`, `seq: u32`, `server_ms: u32`
  - `pos: [f32; 3]`, `vel: [f32; 3]`, `heading: f32`, `pitch: f32`
  - `flags: u16` (`ON_FOOT`, `IN_VEHICLE`, `SPRINTING`, `CROUCHING`, `JUMPING`, `AIMING`, `SHOOTING`, `RAGDOLL`, `DEAD`)
  - `ped_model: u32`, `weapon_hash: u32`
  - `veh_model: u32`, `veh_seat: i8`, `veh_quat: [f32; 4]`, `veh_vel: [f32; 3]`, `veh_steer: f32`, `veh_flags: u8` (brake/headlights/siren/horn)
- **80 ms Jitter Buffer + Hermite / Velocity Interpolation:**
  - Remote players are interpolated between the two surrounding snapshots (using `pos` + `vel` cubic Hermite spline) and extrapolated for up to 120 ms on packet loss — silky smooth at 60+ fps even when base FPS is 20–30 or ping is 80–120 ms.
- **Locomotion & Animation Sync:**
  - Instead of teleporting a frozen ped, drive the remote ped's locomotion/task state from `vel` magnitude (`idle / walk / jog / sprint`), `heading`, and `flags` (aim/shoot/ragdoll/jump), and sync vehicle quaternion + steering + wheel speed when `IN_VEHICLE`.
- **Emerald HUD Integration (`crates/ally-gpu/src/host/menu.rs`):**
  - `F5 -> MULTIPLAYER` tab: mode switch (`Dekubi Online` vs `SunshineMenu DLL`), **Public Lobbies** browser (async `Refresh` querying relay `GET /rooms` + one-click **Join** without alt-tabbing), **Host** (with **Public / Private** toggle + room name), **Join by Room Code**, Nickname, Live Ping (ms) per player, Teleport To / Bring Player, Quick Chat, and 3D emerald nametags (`#00E676`) projected onto the overlay.

### 3. World Sync (Staged)
- **Phase 1 (MVP — Ships First):**
  - Players (up to 8 per room), smooth Hermite interpolation, ped model sync, locomotion/anim flags, vehicle model + orientation + steering sync, host-authoritative **Time of Day** & **Weather**, Quick Chat, Teleport/Bring, and live ping display.
  - Direct UDP + `tools/dekubi-relay` (raw UDP relay + room codes).
- **Phase 2 (Shared World Events):**
  - Synced player-spawned vehicles/props, gunshot/explosion FX triggers, and shared wanted-level / waypoint markers.
- **Phase 3 (Optional Research):**
  - Nearby ambient vehicle/ped owner-migration (hard in RAGE because each client runs independent local AI pools; keep out of Phase 1–2 so MVP ships fast and stable).

---

## Coexistence & Safety Checklist
- When `SunshineMenu (Larp)` mode is selected: `DEKUBI_MP=0` (Dekubi Online opens zero sockets and touches zero entities), `DEKUBI_MOD_DLL` loads `storymenu.dll` as today.
- When `Dekubi Online (Native)` mode is selected: `DEKUBI_MOD_DLL` is not injected; runs on `title_settings.rs` `update_hook` with byte-verified offsets (`ally_loader::tls::same_code`).
- Never commit personal room passwords, IPs, or `online.cfg` into git or portable zips.
