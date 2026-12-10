# dekubi-online-cf — Dekubi Online on Cloudflare (free plan)

Live: `https://dekubi-online.dekubi-ally.workers.dev` — lobby list at `/rooms`.
Protocol and close codes: top of `src/index.ts`. Deploy: `npm i` then `cf deploy` here.

- One Durable Object per room (max 8 players, 8-character codes), one Lobby object for public rooms.
- Security: the room stamps each sender's player id (no impersonation); 60 messages/s per player,
  257-byte messages; names/nicknames stripped of control characters; random codes (32^8) cannot be
  guessed within the free daily limit; silent players dropped after a minute.
- Privacy: Worker logs off; players never see each other's addresses; the lobby shows only code,
  room name, host nickname, player count.
- Free plan: 100,000 requests/day (20 WebSocket messages = 1 request), about 18 player-hours a day
  at 30 updates/s. Past it, rooms stop until 00:00 UTC; the free plan is never charged.
- `../dekubi-relay` is the same idea over UDP, for a VPS later.
