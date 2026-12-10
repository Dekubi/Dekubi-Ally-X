//! Dekubi Online, network side: a WebSocket to the room server
//! (`tools/dekubi-online-cf`) over WinHTTP (system TLS, no extra crate).
//! Nothing connects until [`host`] or [`join`]; the game side reads
//! [`status`] and writes [`set_local`] from the update
//! thread. Plan: `docs/plans/2026-12-08-dekubi-online-client.md`.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows_sys::Win32::Networking::WinHttp::*;

const DEFAULT_SERVER: &str = "dekubi-online.dekubi-ally.workers.dev";
/// The game's state is sent this often (the server drops a player sending over 60/s).
const SEND_EVERY: Duration = Duration::from_millis(33);
/// A bare keep-alive is sent this often while there is no state to send.
const KEEP_ALIVE: Duration = Duration::from_secs(2);
/// Largest state payload the server forwards.
pub const MAX_PAYLOAD: usize = 256;
/// Snapshots kept per remote player (for interpolation).
const KEEP: usize = 8;

/// One message from the room server.
#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    Hosted { code: String, id: u8 },
    Joined { id: u8 },
    Arrived { id: u8, nick: String },
    Left { id: u8 },
    State { id: u8, payload: Vec<u8> },
}

/// Decodes one binary message; `None` for anything malformed.
pub fn decode(m: &[u8]) -> Option<Event> {
    match *m.first()? {
        0x81 if m.len() == 10 && m[1..9].iter().all(u8::is_ascii_alphanumeric) => Some(Event::Hosted {
            code: String::from_utf8(m[1..9].to_vec()).ok()?,
            id: m[9],
        }),
        0x82 if m.len() == 2 => Some(Event::Joined { id: m[1] }),
        0x86 if m.len() >= 2 && m.len() <= 2 + 64 => Some(Event::Arrived {
            id: m[1],
            nick: String::from_utf8_lossy(&m[2..]).chars().filter(|c| !c.is_control()).take(16).collect(),
        }),
        0x87 if m.len() == 2 => Some(Event::Left { id: m[1] }),
        0x03 if m.len() >= 2 && m.len() <= 2 + MAX_PAYLOAD => Some(Event::State { id: m[1], payload: m[2..].to_vec() }),
        _ => None,
    }
}

/// Why the room ended the session, from its close code (`tools/dekubi-online-cf`), short for the F5 row.
fn close_text(code: u16) -> String {
    match code {
        4001 => "no such room (wrong/old code)".into(),
        4002 => "room full".into(),
        4004 => "dropped: too many messages".into(),
        4005 => "dropped: silent for a minute".into(),
        c => format!("closed by the room ({c})"),
    }
}

/// `%XX` for everything but unreserved URL characters.
fn query_escape(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// A remote player as the game side sees it.
#[derive(Clone, Debug, Default)]
pub struct Remote {
    pub nick: String,
    /// Newest last: (when it arrived, payload).
    pub states: Vec<(Instant, Vec<u8>)>,
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    /// "connecting", "in room", or why it ended.
    pub state: String,
    pub code: String,
    pub my_id: Option<u8>,
    pub players: BTreeMap<u8, Remote>,
}

#[derive(Default)]
struct Shared {
    status: Status,
    local: Option<Vec<u8>>,
}

/// The session: its shared state and a number that ends its threads when it changes.
static SESSION: Mutex<Option<Arc<Mutex<Shared>>>> = Mutex::new(None);
static GENERATION: AtomicU64 = AtomicU64::new(0);

fn server() -> String {
    std::env::var("DEKUBI_ONLINE_SERVER").ok().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).unwrap_or_else(|| DEFAULT_SERVER.into())
}

/// Makes a room (public rooms show in the lobby).
pub fn host(name: &str, nick: &str, public: bool) {
    let p = if public { "1" } else { "0" };
    start(format!("/host?name={}&nick={}&public={p}", query_escape(name), query_escape(nick)));
}

/// The player's nickname (`DEKUBI_ONLINE_NICK`, else "Player").
pub fn nick() -> String {
    std::env::var("DEKUBI_ONLINE_NICK").ok().map(|s| s.trim().chars().filter(|c| !c.is_control()).take(16).collect::<String>()).filter(|s| !s.is_empty()).unwrap_or_else(|| "Player".into())
}

/// A room code in `text` (8 letters/digits, spaces and dashes ignored).
pub fn code_in(text: &str) -> Option<String> {
    let c: String = text.chars().filter(|c| !c.is_whitespace() && *c != '-').collect::<String>().to_ascii_uppercase();
    (c.len() == 8 && c.chars().all(|ch| ch.is_ascii_alphanumeric())).then_some(c)
}

/// The clipboard's text, if any.
pub fn clipboard() -> Option<String> {
    use windows_sys::Win32::System::DataExchange::*;
    use windows_sys::Win32::System::Memory::*;
    // SAFETY: the clipboard is opened and closed here; the locked text is NUL-terminated UTF-16
    // (CF_UNICODETEXT = 13), read only while locked.
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let h = GetClipboardData(13);
        let p = if h.is_null() { std::ptr::null_mut() } else { GlobalLock(h) as *const u16 };
        let text = (!p.is_null()).then(|| {
            let len = (0..256).take_while(|&i| *p.add(i) != 0).count();
            String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
        });
        if !p.is_null() {
            GlobalUnlock(h);
        }
        CloseClipboard();
        text
    }
}

fn set_clipboard(text: &str) {
    use windows_sys::Win32::System::DataExchange::*;
    use windows_sys::Win32::System::Memory::*;
    let w = wide(text);
    // SAFETY: a moveable block of the text's size, filled while locked, handed to the
    // clipboard (which then owns it); the clipboard is closed on every path.
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return;
        }
        EmptyClipboard();
        let h = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2);
        if !h.is_null() {
            let p = GlobalLock(h) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                GlobalUnlock(h);
                SetClipboardData(13, h);
            }
        }
        CloseClipboard();
    }
}

/// Joins the room with this 8-character code.
pub fn join(code: &str, nick: &str) {
    let code: String = code.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_uppercase();
    start(format!("/join?code={code}&nick={}", query_escape(nick)));
}

/// Leaves the room (the threads end within a send interval).
pub fn leave() {
    GENERATION.fetch_add(1, Relaxed);
    *SESSION.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// The state to send from now on (the latest wins; resent as a keep-alive).
pub fn set_local(payload: &[u8]) {
    if payload.len() > MAX_PAYLOAD {
        return;
    }
    if let Some(s) = SESSION.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        s.lock().unwrap_or_else(|e| e.into_inner()).local = Some(payload.to_vec());
    }
}

/// The session as it stands; `None` when not in one.
pub fn status() -> Option<Status> {
    let s = SESSION.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
    let st = s.lock().unwrap_or_else(|e| e.into_inner()).status.clone();
    Some(st)
}

fn start(path: String) {
    leave();
    let session_gen = GENERATION.load(Relaxed);
    let shared = Arc::new(Mutex::new(Shared { status: Status { state: "connecting".into(), ..Status::default() }, local: None }));
    *SESSION.lock().unwrap_or_else(|e| e.into_inner()) = Some(shared.clone());
    let _ = std::thread::Builder::new().name("dekubi-online".into()).spawn(move || {
        let set = |why: String| shared.lock().unwrap_or_else(|e| e.into_inner()).status.state = why;
        match Ws::connect(&server(), &path) {
            Ok(ws) => run(Arc::new(ws), shared.clone(), session_gen),
            Err(e) => set(format!("could not connect ({e})")),
        }
    });
}

/// Receives on this thread and sends from a second one until the session ends.
fn run(ws: Arc<Ws>, shared: Arc<Mutex<Shared>>, session_gen: u64) {
    let sender = {
        let (ws, shared) = (ws.clone(), shared.clone());
        std::thread::spawn(move || {
            let mut last = Instant::now();
            while GENERATION.load(Relaxed) == session_gen {
                let local = shared.lock().unwrap_or_else(|e| e.into_inner()).local.clone();
                // No state yet (menu, loading): a bare keep-alive every 2 s, or the room drops us
                // after a minute of silence (close 4005).
                let m = match local {
                    Some(p) => Some([&[0x03][..], &p].concat()),
                    None => (last.elapsed() >= KEEP_ALIVE).then(|| vec![0x03]),
                };
                if let Some(m) = m {
                    if ws.send(&m).is_err() {
                        break;
                    }
                    last = Instant::now();
                }
                std::thread::sleep(SEND_EVERY);
            }
            ws.close();
        })
    };
    let mut buf = vec![0u8; 1024];
    let end = loop {
        let n = match ws.recv(&mut buf) {
            Ok(Some(n)) => n,
            Ok(None) => break close_text(ws.close_code()),
            Err(e) => break format!("connection lost ({e})"),
        };
        if GENERATION.load(Relaxed) != session_gen {
            break "left".into();
        }
        let Some(ev) = decode(&buf[..n]) else { continue };
        let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
        let st = &mut s.status;
        match ev {
            Event::Hosted { code, id } => {
                set_clipboard(&code); // ready to paste to friends
                (st.code, st.my_id, st.state) = (code, Some(id), "in room".into());
            }
            Event::Joined { id } => (st.my_id, st.state) = (Some(id), "in room".into()),
            Event::Arrived { id, nick } => {
                st.players.insert(id, Remote { nick, states: vec![] });
            }
            Event::Left { id } => {
                st.players.remove(&id);
            }
            // An empty one is another player's keep-alive.
            Event::State { payload, .. } if payload.is_empty() => {}
            Event::State { id, payload } => {
                if let Some(r) = st.players.get_mut(&id) {
                    if r.states.len() >= KEEP {
                        r.states.remove(0);
                    }
                    r.states.push((Instant::now(), payload));
                }
            }
        }
    };
    if GENERATION.load(Relaxed) == session_gen {
        let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
        s.status.state = end;
        s.status.players.clear();
        s.local = None; // the sender stops sending
    }
    ws.close();
    let _ = sender.join();
}

type H = *mut core::ffi::c_void;

/// A WinHTTP WebSocket and the handles it came from.
struct Ws {
    session: H,
    connect: H,
    socket: H,
}

// SAFETY: WinHTTP handles may be used from any thread; WinHTTP allows one send
// and one receive in flight at once, which `run` keeps to (one thread each).
unsafe impl Send for Ws {}
unsafe impl Sync for Ws {}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn last_error() -> String {
    format!("error {}", std::io::Error::last_os_error().raw_os_error().unwrap_or(0))
}

impl Ws {
    fn connect(server: &str, path: &str) -> Result<Ws, String> {
        let (agent, host, verb, path) = (wide("DekubiX-Online"), wide(server), wide("GET"), wide(path));
        // SAFETY: plain WinHTTP calls with NUL-terminated wide strings that outlive them;
        // every handle is checked and closed by `Drop` (or here on failure).
        unsafe {
            let session = WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, std::ptr::null(), std::ptr::null(), 0);
            if session.is_null() {
                return Err(last_error());
            }
            let mut ws = Ws { session, connect: std::ptr::null_mut(), socket: std::ptr::null_mut() };
            ws.connect = WinHttpConnect(session, host.as_ptr(), 443, 0);
            if ws.connect.is_null() {
                return Err(last_error());
            }
            let req = WinHttpOpenRequest(ws.connect, verb.as_ptr(), path.as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), WINHTTP_FLAG_SECURE);
            if req.is_null() {
                return Err(last_error());
            }
            let ok = WinHttpSetOption(req, WINHTTP_OPTION_UPGRADE_TO_WEB_SOCKET, std::ptr::null(), 0) != 0
                && WinHttpSendRequest(req, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0) != 0
                && WinHttpReceiveResponse(req, std::ptr::null_mut()) != 0;
            if !ok {
                let e = last_error();
                WinHttpCloseHandle(req);
                return Err(e);
            }
            let mut code = 0u32;
            let mut len = 4u32;
            WinHttpQueryHeaders(req, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, std::ptr::null(), (&raw mut code).cast(), &mut len, std::ptr::null_mut());
            if code != 101 {
                WinHttpCloseHandle(req);
                return Err(format!("server answered {code}"));
            }
            ws.socket = WinHttpWebSocketCompleteUpgrade(req, 0);
            WinHttpCloseHandle(req);
            if ws.socket.is_null() {
                return Err(last_error());
            }
            Ok(ws)
        }
    }

    fn send(&self, m: &[u8]) -> Result<(), u32> {
        // SAFETY: an open socket; `m` lives for the call.
        let e = unsafe { WinHttpWebSocketSend(self.socket, WINHTTP_WEB_SOCKET_BINARY_MESSAGE_BUFFER_TYPE, m.as_ptr().cast(), m.len() as u32) };
        if e == 0 { Ok(()) } else { Err(e) }
    }

    /// One whole message into `buf` (longer ones are dropped); `None` when the server closed.
    fn recv(&self, buf: &mut [u8]) -> Result<Option<usize>, u32> {
        let mut total = 0usize;
        loop {
            let (mut n, mut kind) = (0u32, 0);
            let room = buf.len().saturating_sub(total);
            if room == 0 {
                total = 0; // too long for any of ours: read it to its end and drop it
                continue;
            }
            // SAFETY: an open socket; writes at most `room` bytes after `total`.
            let e = unsafe { WinHttpWebSocketReceive(self.socket, buf[total..].as_mut_ptr().cast(), room as u32, &mut n, &mut kind) };
            if e != 0 {
                return Err(e);
            }
            total += n as usize;
            match kind {
                WINHTTP_WEB_SOCKET_BINARY_MESSAGE_BUFFER_TYPE => return Ok(Some(total)),
                WINHTTP_WEB_SOCKET_BINARY_FRAGMENT_BUFFER_TYPE => {}
                WINHTTP_WEB_SOCKET_CLOSE_BUFFER_TYPE => return Ok(None),
                _ => total = 0, // text: not ours
            }
        }
    }

    /// The close code the server sent (0 if none).
    fn close_code(&self) -> u16 {
        let (mut code, mut used) = (0u16, 0u32);
        // SAFETY: an open socket that received a close frame; no reason buffer asked for.
        unsafe { WinHttpWebSocketQueryCloseStatus(self.socket, &mut code, std::ptr::null_mut(), 0, &mut used) };
        code
    }

    /// Sends the close frame without waiting for the server's (a blocked receive then ends).
    fn close(&self) {
        // SAFETY: an open socket; a second shutdown just fails.
        unsafe { WinHttpWebSocketShutdown(self.socket, WINHTTP_WEB_SOCKET_SUCCESS_CLOSE_STATUS as u16, std::ptr::null(), 0) };
    }
}

impl Drop for Ws {
    fn drop(&mut self) {
        // SAFETY: handles this owns; null ones are skipped.
        unsafe {
            for h in [self.socket, self.connect, self.session] {
                if !h.is_null() {
                    WinHttpCloseHandle(h);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_codes_say_why_and_fit_the_f5_row() {
        assert_eq!(close_text(4005), "dropped: silent for a minute");
        assert_eq!(close_text(1000), "closed by the room (1000)");
        for c in [4001, 4002, 4004, 4005, 1006] {
            assert!(close_text(c).len() <= 30, "{c}");
        }
    }

    #[test]
    fn decodes_server_messages_and_refuses_bad_ones() {
        assert_eq!(decode(b"\x81ABCD2345\x00"), Some(Event::Hosted { code: "ABCD2345".into(), id: 0 }));
        assert_eq!(decode(&[0x82, 3]), Some(Event::Joined { id: 3 }));
        assert_eq!(decode(b"\x86\x01b\x07ob"), Some(Event::Arrived { id: 1, nick: "bob".into() }));
        assert_eq!(decode(&[0x87, 1]), Some(Event::Left { id: 1 }));
        assert_eq!(decode(&[0x03, 2, 9, 9]), Some(Event::State { id: 2, payload: vec![9, 9] }));
        for bad in [&[][..], &[0x81, b'A'], b"\x81ABC!2345\x00", &[0x82], &[0x87, 1, 2], &[0x03], &[0x55, 1]] {
            assert_eq!(decode(bad), None, "{bad:?}");
        }
        assert_eq!(decode(&[vec![0x03, 1], vec![0; MAX_PAYLOAD + 1]].concat()), None);
    }

    #[test]
    fn finds_codes_in_pasted_text() {
        assert_eq!(code_in(" abcd-2345
"), Some("ABCD2345".into()));
        assert_eq!(code_in("ABCD234"), None);
        assert_eq!(code_in("ABCD 2345 extra"), None);
    }

    #[test]
    fn escapes_query_values() {
        assert_eq!(query_escape("a b&c=d/é"), "a%20b%26c%3Dd%2F%C3%A9");
    }

    /// Live check against the deployed server: `cargo test -p larp-hle online -- --ignored`.
    #[test]
    #[ignore = "needs the internet"]
    fn live_host_join_and_state() {
        let a = Ws::connect(DEFAULT_SERVER, "/host?name=test&nick=a&public=0").unwrap();
        let mut buf = [0u8; 512];
        let n = a.recv(&mut buf).unwrap().unwrap();
        let Some(Event::Hosted { code, .. }) = decode(&buf[..n]) else { panic!("{:?}", &buf[..n]) };
        let b = Ws::connect(DEFAULT_SERVER, &format!("/join?code={code}&nick=b")).unwrap();
        let n = b.recv(&mut buf).unwrap().unwrap();
        assert_eq!(decode(&buf[..n]), Some(Event::Joined { id: 1 }));
        a.send(&[0x03, 7, 7]).unwrap();
        loop {
            let n = b.recv(&mut buf).unwrap().unwrap();
            if let Some(Event::State { id, payload }) = decode(&buf[..n]) {
                assert_eq!((id, payload), (0, vec![7, 7]));
                break;
            }
        }
        a.close();
        b.close();
    }
}
