// SPDX-License-Identifier: GPL-3.0-or-later
// Dekubi Online on Cloudflare: rooms (one Durable Object each) relay player
// state over WebSocket; one Lobby object lists public rooms.
//
//   GET /rooms                                   public rooms as JSON
//   GET /host?name=&nick=&public=1  (WebSocket)  makes a room; first message 0x81 [code 8][id]
//   GET /join?code=&nick=           (WebSocket)  first message 0x82 [id]
// Binary messages, client -> room: 0x03 [payload <= 256]  (state; the room stamps the sender's id)
//                  room -> client: 0x03 [id][payload], 0x86 [id][nick utf8] joined, 0x87 [id] left
// Close codes: 4001 no such room, 4002 room full, 4004 too many messages, 4005 silent for a minute
// (clients send state, or a 0x03 keep-alive, at least every few seconds).
//
// Privacy: nothing is logged; clients never see each other's addresses; the
// lobby shows only code, room name, host nickname and player count.

import { DurableObject } from "cloudflare:workers";

interface Env {
  ROOM: DurableObjectNamespace<Room>;
  LOBBY: DurableObjectNamespace<Lobby>;
}

const MAX_PLAYERS = 8;
const MAX_STATE = 257; // type byte + 256 payload
const MAX_RATE = 60; // messages per second per player (game sends 30)
const CODE_CHARS = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const STALE_MS = 3 * 60_000;

/** Visible text only, at most `max` characters. */
function clean(s: string | null, max: number): string {
  return (s ?? "").replace(/[\u0000-\u001f\u007f-\u009f]/g, "").trim().slice(0, max);
}

function newCode(): string {
  const b = crypto.getRandomValues(new Uint8Array(8));
  return Array.from(b, (x) => CODE_CHARS[x % CODE_CHARS.length]).join("");
}

export default {
  async fetch(req: Request, env: Env): Promise<Response> {
    const url = new URL(req.url);
    if (req.method === "GET" && url.pathname === "/rooms") {
      const rooms = await env.LOBBY.get(env.LOBBY.idFromName("lobby")).list();
      return Response.json(rooms, { headers: { "Access-Control-Allow-Origin": "*", "Cache-Control": "no-store" } });
    }
    const ws = req.headers.get("Upgrade")?.toLowerCase() === "websocket";
    if (!ws || (url.pathname !== "/host" && url.pathname !== "/join")) {
      return new Response("Dekubi Online", { status: 404 });
    }
    const nick = clean(url.searchParams.get("nick"), 16) || "player";
    if (url.pathname === "/host") {
      const code = newCode();
      const name = clean(url.searchParams.get("name"), 32) || `${nick}'s room`;
      const pub = url.searchParams.get("public") === "1";
      return env.ROOM.get(env.ROOM.idFromName(code)).fetch(roomReq(req, { code, nick, name, pub: pub ? "1" : "" }));
    }
    const code = (url.searchParams.get("code") ?? "").toUpperCase().replace(/[^A-Z0-9]/g, "");
    if (code.length !== 8) return new Response("bad code", { status: 400 });
    return env.ROOM.get(env.ROOM.idFromName(code)).fetch(roomReq(req, { code, nick }));
  },
} satisfies ExportedHandler<Env>;

/** The upgrade request passed to a room, with the cleaned fields (a host's carry `name`). */
function roomReq(req: Request, fields: Record<string, string>): Request {
  const u = new URL("https://room/");
  for (const [k, v] of Object.entries(fields)) u.searchParams.set(k, v);
  return new Request(u, { headers: req.headers });
}

interface Seat {
  id: number;
  nick: string;
}
interface Info {
  code: string;
  name: string;
  pub: boolean;
  host: string;
}

export class Room extends DurableObject<Env> {
  /** Messages per socket in the current second (lost on hibernation, which only happens when quiet). */
  rate = new Map<WebSocket, { sec: number; n: number }>();

  async fetch(req: Request): Promise<Response> {
    const q = new URL(req.url).searchParams;
    const code = q.get("code")!;
    const nick = q.get("nick")!;
    const host = q.has("name") ? { name: q.get("name")!, pub: q.get("pub") === "1" } : null;
    let info = await this.ctx.storage.get<Info>("info");
    const seats = this.ctx.getWebSockets().map((w) => w.deserializeAttachment() as Seat);
    if (host) {
      if (info && seats.length) return new Response("try again", { status: 409 }); // code collision
      info = { code, name: host.name, pub: host.pub, host: nick };
      await this.ctx.storage.put("info", info);
    }
    const pair = new WebSocketPair();
    const [client, server] = [pair[0], pair[1]];
    this.ctx.acceptWebSocket(server);
    if (!info || !seats.length && !host) {
      server.close(4001, "no such room");
      return new Response(null, { status: 101, webSocket: client });
    }
    if (seats.length >= MAX_PLAYERS) {
      server.close(4002, "room full");
      return new Response(null, { status: 101, webSocket: client });
    }
    const id = [...Array(MAX_PLAYERS).keys()].find((i) => !seats.some((s) => s.id === i))!;
    server.serializeAttachment({ id, nick } satisfies Seat);
    this.rate.set(server, { sec: Math.floor(Date.now() / 1000), n: 0 }); // counts as heard now
    const enc = new TextEncoder();
    if (host) server.send(new Uint8Array([0x81, ...enc.encode(code), id]));
    else server.send(new Uint8Array([0x82, id]));
    for (const s of seats) {
      server.send(new Uint8Array([0x86, s.id, ...enc.encode(s.nick)]));
    }
    this.others(server, new Uint8Array([0x86, id, ...enc.encode(nick)]));
    await this.publish();
    if (!(await this.ctx.storage.getAlarm())) await this.ctx.storage.setAlarm(Date.now() + 60_000);
    return new Response(null, { status: 101, webSocket: client });
  }

  others(from: WebSocket, msg: Uint8Array) {
    for (const w of this.ctx.getWebSockets()) {
      if (w !== from) {
        try {
          w.send(msg);
        } catch {
          /* closing */
        }
      }
    }
  }

  async webSocketMessage(ws: WebSocket, msg: ArrayBuffer | string) {
    const sec = Math.floor(Date.now() / 1000);
    const r = this.rate.get(ws);
    if (!r || r.sec !== sec) this.rate.set(ws, { sec, n: 1 });
    else if (++r.n > MAX_RATE) return ws.close(4004, "too many messages");
    if (typeof msg === "string" || msg.byteLength < 1 || msg.byteLength > MAX_STATE) return;
    const p = new Uint8Array(msg);
    if (p[0] !== 0x03) return;
    const me = ws.deserializeAttachment() as Seat;
    const out = new Uint8Array(p.length + 1);
    out.set([0x03, me.id]);
    out.set(p.subarray(1), 2);
    this.others(ws, out);
  }

  async webSocketClose(ws: WebSocket, code: number) {
    try {
      ws.close(code === 1005 ? 1000 : code, "bye"); // completes the client's close at once
    } catch {
      /* already closed */
    }
    await this.leave(ws);
  }

  async webSocketError(ws: WebSocket) {
    await this.leave(ws);
  }

  async leave(ws: WebSocket) {
    this.rate.delete(ws);
    const me = ws.deserializeAttachment() as Seat | null;
    if (me) this.others(ws, new Uint8Array([0x87, me.id]));
    await this.publish(ws);
  }

  /** Tells the lobby this room's player count (gone when empty). */
  async publish(leaving?: WebSocket) {
    const info = await this.ctx.storage.get<Info>("info");
    if (!info) return;
    const players = this.ctx.getWebSockets().filter((w) => w !== leaving).length;
    const lobby = this.env.LOBBY.get(this.env.LOBBY.idFromName("lobby"));
    if (players === 0) {
      await lobby.remove(info.code);
      await this.ctx.storage.deleteAll();
      return;
    }
    if (info.pub) await lobby.put({ code: info.code, name: info.name, host: info.host, players, max: MAX_PLAYERS });
  }

  async alarm() {
    // Players send ~30 times a second: one silent for a minute (or since the object woke) is gone.
    const now = Math.floor(Date.now() / 1000);
    for (const w of this.ctx.getWebSockets()) {
      const r = this.rate.get(w);
      if (!r || now - r.sec > 60) w.close(4005, "silent");
    }
    if (this.ctx.getWebSockets().length) {
      await this.publish();
      await this.ctx.storage.setAlarm(Date.now() + 60_000);
    }
  }
}

interface Listed {
  code: string;
  name: string;
  host: string;
  players: number;
  max: number;
}

export class Lobby extends DurableObject<Env> {
  async put(room: Listed) {
    await this.ctx.storage.put(`r:${room.code}`, { ...room, at: Date.now() });
  }

  async remove(code: string) {
    await this.ctx.storage.delete(`r:${code}`);
  }

  async list(): Promise<Listed[]> {
    const now = Date.now();
    const all = await this.ctx.storage.list<Listed & { at: number }>({ prefix: "r:", limit: 500 });
    const out: Listed[] = [];
    for (const [key, r] of all) {
      // A room that stopped refreshing (its object was reset) drops off.
      if (now - r.at > STALE_MS) await this.ctx.storage.delete(key);
      else out.push({ code: r.code, name: r.name, host: r.host, players: r.players, max: r.max });
    }
    return out.slice(0, 100);
  }
}
