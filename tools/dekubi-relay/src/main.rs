// SPDX-License-Identifier: GPL-3.0-or-later
//! dekubi-relay: the Dekubi Online room server. Players behind any router
//! (CGNAT included) send UDP to it; it forwards each player's state to the
//! others in their room. `GET /rooms` lists public rooms for the lobby.
//!
//! Usage: `dekubi-relay [udp_addr] [http_addr]` (default 0.0.0.0:40001, 0.0.0.0:40002).
//!
//! UDP packets, first byte the type (replies have the high bit set):
//! - 0x05 PING  `[bytes<=16]` -> 0x85 `[same bytes][cookie 8]`
//! - 0x01 HOST  `[public][name_len][name<=32][nick_len][nick<=16][cookie 8]` -> 0x81 `[code 6][id]`
//! - 0x02 JOIN  `[code 6][nick_len][nick<=16][cookie 8]` -> 0x82 `[id]`, others get 0x86 `[id][nick_len][nick]`
//! - 0x03 STATE `[code 6][id][payload<=256]` -> forwarded unchanged to the room's other players
//! - 0x04 LEAVE `[code 6][id]` -> others get 0x87 `[id]`
//!
//! Security: the cookie is a keyed hash of the sender's address, sent only to that
//! address, so nobody can host or join for an address they cannot receive at
//! (no spoofed members, no reflection at third parties). Per-IP limits on packets
//! and on HOST/JOIN tries (room-code guessing); STATE only from the member it
//! names. Nothing is written to disk or logged; `/rooms` shows no addresses.
//! - errors: 0x83 `[reason]`: 1 no such room, 2 room full, 3 refused (bad packet, already in a room, limits)

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, UdpSocket};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAX_ROOMS: usize = 256;
const MAX_PLAYERS: usize = 8;
const MAX_HOSTED_PER_IP: usize = 4;
const MAX_PAYLOAD: usize = 256;
const TIMEOUT: Duration = Duration::from_secs(15);
const CODE_CHARS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
/// Per source IP, each [`LIMIT_WINDOW`]: packets (8 players x 30 Hz behind one router fit) and HOST/JOIN tries.
const LIMIT_WINDOW: Duration = Duration::from_secs(10);
const LIMIT_PACKETS: u32 = 4000;
const LIMIT_TRIES: u32 = 10;
const MAX_HTTP: usize = 32;
const MAX_TRACKED: usize = 65536;

type Out = Vec<(SocketAddr, Vec<u8>)>;

struct Player {
    id: u8,
    addr: SocketAddr,
    nick: String,
    seen: Instant,
}

struct Room {
    name: String,
    public: bool,
    host_ip: IpAddr,
    players: Vec<Player>,
}

#[derive(Default)]
struct Relay {
    rooms: HashMap<[u8; 6], Room>,
    seed: u64,
    /// Randomly keyed per run: the cookie's secret.
    key: std::collections::hash_map::RandomState,
    /// Per IP: window start, packets, HOST/JOIN tries.
    limits: HashMap<IpAddr, (Instant, u32, u32)>,
}

/// `len`-prefixed UTF-8 at `p[at..]`, at most `max` bytes: the text and where it ends.
fn text(p: &[u8], at: usize, max: usize) -> Option<(String, usize)> {
    let n = *p.get(at)? as usize;
    let s = p.get(at + 1..at + 1 + n).filter(|_| n <= max)?;
    Some((std::str::from_utf8(s).ok()?.to_owned(), at + 1 + n))
}

fn code_at(p: &[u8]) -> Option<[u8; 6]> {
    p.get(1..7)?.try_into().ok()
}

fn refuse(to: SocketAddr, reason: u8) -> Out {
    vec![(to, vec![0x83, reason])]
}

impl Relay {
    fn handle(&mut self, now: Instant, from: SocketAddr, p: &[u8]) -> Out {
        let Some(&kind) = p.first() else { return vec![] };
        // A flood from many (spoofed) IPs must not grow the table without end.
        if self.limits.len() >= MAX_TRACKED && !self.limits.contains_key(&from.ip()) {
            return vec![];
        }
        let l = self.limits.entry(from.ip()).or_insert((now, 0, 0));
        if now.duration_since(l.0) >= LIMIT_WINDOW {
            *l = (now, 0, 0);
        }
        l.1 += 1;
        l.2 += u32::from(kind == 0x01 || kind == 0x02);
        if l.1 > LIMIT_PACKETS || ((kind == 0x01 || kind == 0x02) && l.2 > LIMIT_TRIES) {
            return vec![];
        }
        // Any packet from a player keeps them in their room.
        if let Some(pl) = self.rooms.values_mut().flat_map(|r| r.players.iter_mut()).find(|pl| pl.addr == from) {
            pl.seen = now;
        }
        match kind {
            0x01 => self.host(now, from, p),
            0x02 => self.join(now, from, p),
            0x03 => self.member(from, p).map_or(vec![], |(code, _)| self.others(code, from, p)),
            0x04 => match self.member(from, p) {
                Some((code, id)) => {
                    let out = self.others(code, from, &[0x87, id]);
                    self.remove(code, from);
                    out
                }
                None => vec![],
            },
            0x05 if p.len() <= 17 => {
                let mut r = p.to_vec();
                r[0] = 0x85;
                r.extend_from_slice(&self.cookie(from));
                vec![(from, r)]
            }
            _ => vec![],
        }
    }

    fn cookie(&self, addr: SocketAddr) -> [u8; 8] {
        use std::hash::BuildHasher;
        self.key.hash_one(addr).to_le_bytes()
    }

    /// Whether `p` ends at `at` with the sender's cookie.
    fn cookie_ok(&self, from: SocketAddr, p: &[u8], at: usize) -> bool {
        p.len() == at + 8 && p[at..] == self.cookie(from)
    }

    fn in_a_room(&self, from: SocketAddr) -> bool {
        self.rooms.values().any(|r| r.players.iter().any(|pl| pl.addr == from))
    }

    fn host(&mut self, now: Instant, from: SocketAddr, p: &[u8]) -> Out {
        let Some(public) = p.get(1).map(|&b| b != 0) else { return vec![] };
        let Some((name, at)) = text(p, 2, 32) else { return refuse(from, 3) };
        let Some((nick, at)) = text(p, at, 16) else { return refuse(from, 3) };
        if !self.cookie_ok(from, p, at) {
            return vec![];
        }
        let hosted = self.rooms.values().filter(|r| r.host_ip == from.ip()).count();
        if self.in_a_room(from) || self.rooms.len() >= MAX_ROOMS || hosted >= MAX_HOSTED_PER_IP {
            return refuse(from, 3);
        }
        let code = loop {
            let c = self.new_code();
            if !self.rooms.contains_key(&c) {
                break c;
            }
        };
        let players = vec![Player { id: 0, addr: from, nick, seen: now }];
        self.rooms.insert(code, Room { name, public, host_ip: from.ip(), players });
        let mut r = vec![0x81];
        r.extend_from_slice(&code);
        r.push(0);
        vec![(from, r)]
    }

    fn join(&mut self, now: Instant, from: SocketAddr, p: &[u8]) -> Out {
        let (Some(code), Some((nick, at))) = (code_at(p), text(p, 7, 16)) else { return refuse(from, 3) };
        if !self.cookie_ok(from, p, at) {
            return vec![];
        }
        if self.in_a_room(from) {
            return refuse(from, 3);
        }
        let Some(room) = self.rooms.get_mut(&code) else { return refuse(from, 1) };
        if room.players.len() >= MAX_PLAYERS {
            return refuse(from, 2);
        }
        let id = (0..MAX_PLAYERS as u8).find(|i| room.players.iter().all(|pl| pl.id != *i)).unwrap_or(0);
        let mut hello = vec![0x86, id, nick.len() as u8];
        hello.extend_from_slice(nick.as_bytes());
        let mut out: Out = room.players.iter().map(|pl| (pl.addr, hello.clone())).collect();
        room.players.push(Player { id, addr: from, nick, seen: now });
        out.push((from, vec![0x82, id]));
        out
    }

    /// The room code and id of a STATE / LEAVE sender, if it really is that player.
    fn member(&self, from: SocketAddr, p: &[u8]) -> Option<([u8; 6], u8)> {
        let (code, id) = (code_at(p)?, *p.get(7)?);
        let ok = p.len() <= 8 + MAX_PAYLOAD
            && self.rooms.get(&code)?.players.iter().any(|pl| pl.addr == from && pl.id == id);
        ok.then_some((code, id))
    }

    fn others(&self, code: [u8; 6], from: SocketAddr, p: &[u8]) -> Out {
        self.rooms[&code].players.iter().filter(|pl| pl.addr != from).map(|pl| (pl.addr, p.to_vec())).collect()
    }

    fn remove(&mut self, code: [u8; 6], addr: SocketAddr) {
        if let Some(r) = self.rooms.get_mut(&code) {
            r.players.retain(|pl| pl.addr != addr);
            if r.players.is_empty() {
                self.rooms.remove(&code);
            }
        }
    }

    /// Drops players silent for [`TIMEOUT`] (telling the rest) and empty rooms.
    fn sweep(&mut self, now: Instant) -> Out {
        let mut out = vec![];
        for r in self.rooms.values_mut() {
            let gone: Vec<u8> = r.players.iter().filter(|pl| now.duration_since(pl.seen) >= TIMEOUT).map(|pl| pl.id).collect();
            r.players.retain(|pl| !gone.contains(&pl.id));
            for id in gone {
                out.extend(r.players.iter().map(|pl| (pl.addr, vec![0x87, id])));
            }
        }
        self.rooms.retain(|_, r| !r.players.is_empty());
        self.limits.retain(|_, l| now.duration_since(l.0) < LIMIT_WINDOW);
        out
    }

    fn new_code(&mut self) -> [u8; 6] {
        if self.seed == 0 {
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
            self.seed = t.as_nanos() as u64 | 1;
        }
        std::array::from_fn(|_| {
            // xorshift64; codes only need to be hard to guess by accident.
            self.seed ^= self.seed << 13;
            self.seed ^= self.seed >> 7;
            self.seed ^= self.seed << 17;
            CODE_CHARS[(self.seed >> 32) as usize % CODE_CHARS.len()]
        })
    }

    fn rooms_json(&self) -> String {
        let list: Vec<String> = self
            .rooms
            .iter()
            .filter(|(_, r)| r.public)
            .map(|(code, r)| {
                let host = r.players.iter().find(|pl| pl.id == 0).or(r.players.first()).map_or("", |pl| pl.nick.as_str());
                format!(
                    "{{\"code\":\"{}\",\"name\":\"{}\",\"host\":\"{}\",\"players\":{},\"max\":{MAX_PLAYERS}}}",
                    String::from_utf8_lossy(code),
                    esc(&r.name),
                    esc(host),
                    r.players.len()
                )
            })
            .collect();
        format!("[{}]", list.join(","))
    }
}

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o
}

fn serve_http(addr: String, relay: Arc<Mutex<Relay>>) {
    let listener = TcpListener::bind(&addr).unwrap_or_else(|e| panic!("http bind {addr}: {e}"));
    let open = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    for stream in listener.incoming().flatten() {
        use std::sync::atomic::Ordering::Relaxed;
        if open.fetch_add(1, Relaxed) >= MAX_HTTP {
            open.fetch_sub(1, Relaxed);
            continue; // dropped: closes the connection
        }
        let (relay, open) = (relay.clone(), open.clone());
        std::thread::spawn(move || {
            let mut s = stream;
            let _ = s.set_write_timeout(Some(Duration::from_secs(2)));
            let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap_or(0);
            let (status, body) = if buf[..n].starts_with(b"GET /rooms ") {
                ("200 OK", relay.lock().unwrap_or_else(|e| e.into_inner()).rooms_json())
            } else {
                ("404 Not Found", "[]".into())
            };
            let _ = write!(
                s,
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            open.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
        });
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let udp_addr = args.next().unwrap_or_else(|| "0.0.0.0:40001".into());
    let http_addr = args.next().unwrap_or_else(|| "0.0.0.0:40002".into());
    let sock = UdpSocket::bind(&udp_addr).unwrap_or_else(|e| panic!("udp bind {udp_addr}: {e}"));
    sock.set_read_timeout(Some(Duration::from_millis(200))).expect("read timeout");
    let relay = Arc::new(Mutex::new(Relay::default()));
    let r = relay.clone();
    println!("dekubi-relay: UDP {udp_addr}, lobby HTTP {http_addr}");
    std::thread::spawn(move || serve_http(http_addr, r));
    let mut buf = [0u8; 1500];
    let mut last_sweep = Instant::now();
    loop {
        let got = sock.recv_from(&mut buf).ok();
        let now = Instant::now();
        let mut relay = relay.lock().unwrap_or_else(|e| e.into_inner());
        let mut out = got.map_or(vec![], |(n, from)| relay.handle(now, from, &buf[..n]));
        if now.duration_since(last_sweep) >= Duration::from_secs(1) {
            out.extend(relay.sweep(now));
            last_sweep = now;
        }
        drop(relay);
        for (to, p) in out {
            let _ = sock.send_to(&p, to);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(port: u16) -> SocketAddr {
        SocketAddr::from(([10, 0, 0, port as u8], port))
    }

    fn host(r: &mut Relay, now: Instant, from: SocketAddr, public: bool, name: &str) -> [u8; 6] {
        let mut p = vec![0x01, public as u8, name.len() as u8];
        p.extend_from_slice(name.as_bytes());
        p.extend_from_slice(&[4, b'h', b'o', b's', b't']);
        p.extend_from_slice(&r.cookie(from));
        let out = r.handle(now, from, &p);
        assert_eq!(out[0].1[0], 0x81);
        out[0].1[1..7].try_into().unwrap()
    }

    fn join(r: &mut Relay, now: Instant, from: SocketAddr, code: [u8; 6]) -> Out {
        let mut p = vec![0x02];
        p.extend_from_slice(&code);
        p.extend_from_slice(&[3, b'b', b'o', b'b']);
        p.extend_from_slice(&r.cookie(from));
        r.handle(now, from, &p)
    }

    fn state(code: [u8; 6], id: u8) -> Vec<u8> {
        let mut p = vec![0x03];
        p.extend_from_slice(&code);
        p.extend_from_slice(&[id, 1, 2, 3]);
        p
    }

    #[test]
    fn host_join_and_forward_state() {
        let (mut r, now) = (Relay::default(), Instant::now());
        let code = host(&mut r, now, a(1), true, "room");
        let out = join(&mut r, now, a(2), code);
        assert!(out.contains(&(a(2), vec![0x82, 1])));
        assert!(out.contains(&(a(1), vec![0x86, 1, 3, b'b', b'o', b'b'])));
        assert_eq!(r.handle(now, a(1), &state(code, 0)), vec![(a(2), state(code, 0))]);
    }

    #[test]
    fn spoofed_state_and_double_join_are_refused() {
        let (mut r, now) = (Relay::default(), Instant::now());
        let code = host(&mut r, now, a(1), false, "x");
        join(&mut r, now, a(2), code);
        assert!(r.handle(now, a(3), &state(code, 0)).is_empty());
        assert!(r.handle(now, a(2), &state(code, 0)).is_empty());
        assert_eq!(join(&mut r, now, a(2), code), vec![(a(2), vec![0x83, 3])]);
        assert_eq!(join(&mut r, now, a(3), *b"NOPE22"), vec![(a(3), vec![0x83, 1])]);
    }

    #[test]
    fn full_room_and_bad_packets() {
        let (mut r, now) = (Relay::default(), Instant::now());
        let code = host(&mut r, now, a(1), true, "x");
        for i in 2..=8 {
            join(&mut r, now, a(i), code);
        }
        assert_eq!(join(&mut r, now, a(9), code), vec![(a(9), vec![0x83, 2])]);
        for p in [&[][..], &[0x01], &[0x01, 1, 200], &[0x02, b'A'], &[0x03, 1, 2], &[0x04]] {
            r.handle(now, a(50), p);
        }
        assert_eq!(r.rooms.len(), 1);
    }

    #[test]
    fn timeout_and_leave_clean_up() {
        let (mut r, now) = (Relay::default(), Instant::now());
        let code = host(&mut r, now, a(1), true, "x");
        join(&mut r, now, a(2), code);
        r.handle(now + Duration::from_secs(10), a(2), &[0x05, 7]);
        let out = r.sweep(now + Duration::from_secs(16));
        assert_eq!(out, vec![(a(2), vec![0x87, 0])]);
        let mut leave = vec![0x04];
        leave.extend_from_slice(&code);
        leave.push(1);
        r.handle(now + Duration::from_secs(16), a(2), &leave);
        assert!(r.rooms.is_empty());
    }

    #[test]
    fn lobby_lists_public_rooms_escaped() {
        let (mut r, now) = (Relay::default(), Instant::now());
        let code = host(&mut r, now, a(1), true, "a\"b\\c\n");
        host(&mut r, now, a(2), false, "hidden");
        let json = r.rooms_json();
        let code = String::from_utf8_lossy(&code);
        assert_eq!(json, format!("[{{\"code\":\"{code}\",\"name\":\"a\\\"b\\\\c\\u000a\",\"host\":\"host\",\"players\":1,\"max\":8}}]"));
    }

    #[test]
    fn spoofed_join_without_cookie_and_code_guessing_are_refused() {
        let (mut r, now) = (Relay::default(), Instant::now());
        let code = host(&mut r, now, a(1), false, "x");
        // A JOIN carrying another address's cookie (spoofed source) is ignored.
        let mut p = vec![0x02];
        p.extend_from_slice(&code);
        p.extend_from_slice(&[1, b'v']);
        p.extend_from_slice(&r.cookie(a(9)));
        assert!(r.handle(now, a(2), &p).is_empty());
        // Ping gives the cookie only to the asker.
        let pong = r.handle(now, a(2), &[0x05, 1]);
        assert_eq!(pong, vec![(a(2), [&[0x85, 1][..], &r.cookie(a(2))].concat())]);
        // Guessing codes: after LIMIT_TRIES tries the IP gets no answers.
        for _ in 0..LIMIT_TRIES {
            join(&mut r, now, a(3), *b"GUESS2");
        }
        assert!(join(&mut r, now, a(3), code).is_empty());
        assert_eq!(join(&mut r, now + LIMIT_WINDOW, a(3), code).last().unwrap().1[0], 0x82);
    }

    #[test]
    fn host_limit_per_ip() {
        let (mut r, now) = (Relay::default(), Instant::now());
        for port in 1..=4 {
            host(&mut r, now, SocketAddr::from(([1, 1, 1, 1], port)), true, "x");
        }
        let mut p = vec![0x01, 1, 1, b'x', 1, b'y'];
        p.extend_from_slice(&r.cookie(SocketAddr::from(([1, 1, 1, 1], 5))));
        assert_eq!(r.handle(now, SocketAddr::from(([1, 1, 1, 1], 5)), &p), vec![(SocketAddr::from(([1, 1, 1, 1], 5)), vec![0x83, 3])]);
    }
}
