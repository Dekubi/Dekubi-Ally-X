//! Offline only. Adapted from Larp More Better 0.9.0 achievements.rs
//! (progress protocol, bounded JSON parser and quiet import policy).
//! Keep only title-local numeric progress. No headers, account or token data.

use std::ffi::{c_char, c_void};
use std::path::Path;
use std::sync::{OnceLock, mpsc};
use std::time::{Duration, Instant};

const MAX_PAYLOAD_BYTES: usize = 64 * 1024;
const MAX_ACHIEVEMENT_ID: u32 = 4096;
const HEADER: &str = "dekubi-offline-progress-v1";
type Updates = Vec<(u32, u8)>;
static QUEUE: OnceLock<mpsc::SyncSender<Updates>> = OnceLock::new();

pub fn start(title: u32, settings: &Path) {
    if !matches!(title, 0x7952_987A | 0x2053_159A)
        || !larp_gpu::startup::var("LARP_ACHIEVEMENTS").is_ok_and(|v| v.trim() == "1")
    {
        return;
    }
    let path = settings.with_file_name("offline-achievements-v1.tsv");
    let (tx, rx) = mpsc::sync_channel(32);
    if std::thread::Builder::new().name("larp-achievements".into())
        .spawn(move || {
            if let Err(e) = track(&path, rx) {
                tracing::warn!(error = %e, "offline achievement tracking stopped");
            }
        }).is_ok()
    {
        let _ = QUEUE.set(tx);
    } else {
        tracing::warn!("offline achievement worker unavailable");
    }
}

#[derive(Default)]
struct Progress {
    entries: std::collections::BTreeMap<u32, u8>,
    seeded: bool,
}

impl Progress {
    fn decode(text: &str) -> Option<Self> {
        let mut rows = text.lines();
        if rows.next()? != HEADER {
            return None;
        }
        let mut state = Self { seeded: rows.next()?.parse().ok()?, ..Default::default() };
        for row in rows {
            let (id, pct) = row.split_once('\t')?;
            let id = id.parse().ok()?;
            let pct = pct.parse().ok()?;
            if !(1..=MAX_ACHIEVEMENT_ID).contains(&id) || pct > 100 || state.entries.insert(id, pct).is_some() {
                return None;
            }
        }
        Some(state)
    }

    fn encode(&self) -> String {
        use std::fmt::Write as _;
        let mut out = format!("{HEADER}\n{}\n", self.seeded);
        for (id, pct) in &self.entries {
            let _ = writeln!(out, "{id}\t{pct}");
        }
        out
    }

    fn apply(&mut self, batch: Updates, elapsed: Duration) -> Vec<u32> {
        self.seeded |= elapsed >= Duration::from_secs(60);
        let mut unlocked = Vec::new();
        for (id, pct) in batch {
            let old = self.entries.entry(id).or_default();
            if pct > *old {
                *old = pct;
                if self.seeded && pct == 100 {
                    unlocked.push(id);
                }
            }
        }
        unlocked
    }
}

fn track(path: &Path, rx: mpsc::Receiver<Updates>) -> std::io::Result<()> {
    let invalid = || std::io::Error::other("unknown offline progress file, left untouched");
    if let Ok(meta) = std::fs::symlink_metadata(path)
        && (!meta.is_file() || meta.len() > MAX_PAYLOAD_BYTES as u64)
    {
        return Err(invalid());
    }
    let mut previous = crate::settings::read_ini_utf8(path)?;
    let mut state = match previous.as_deref() {
        Some(text) => Progress::decode(text).ok_or_else(invalid)?,
        None => Progress::default(),
    };
    let mut first = None;
    for updates in rx {
        let unlocked = state.apply(updates, first.get_or_insert_with(Instant::now).elapsed());
        let next = state.encode();
        if previous.as_ref() != Some(&next) {
            crate::settings::save_ini(path, previous.as_deref(), &next)?;
            previous = Some(next);
        }
        for id in unlocked {
            larp_gpu::overlay::advisor::achievement(id);
        }
    }
    Ok(())
}

pub(crate) fn observe(method: *const c_char, url: *const c_char, size: usize, body: *const c_void) {
    use windows_sys::Win32::System::{Diagnostics::Debug::ReadProcessMemory, Threading::GetCurrentProcess};
    let Some(queue) = QUEUE.get() else { return };
    if method.is_null() || body.is_null() || !(1..=MAX_PAYLOAD_BYTES).contains(&size)
        || url.is_null()
    {
        return;
    }
    let read = |ptr: *const c_void, out: &mut [u8]| {
        let mut got = 0;
        unsafe {
            ReadProcessMemory(GetCurrentProcess(), ptr, out.as_mut_ptr().cast(), out.len(), &mut got) != 0
                && got == out.len()
        }
    };
    let mut verb = [0; 5];
    if !read(method.cast(), &mut verb) || !verb.eq_ignore_ascii_case(b"POST\0") {
        return;
    }
    // Stop at the first terminator. Read in page-bounded chunks so a valid
    // string at the end of a readable page never touches the next page.
    let mut address = [0u8; 1024];
    let mut offset = 0;
    while offset < address.len() {
        let at = url.wrapping_add(offset);
        let n = (4096 - (at as usize & 4095)).min(64).min(address.len() - offset);
        if !read(at.cast(), &mut address[offset..offset + n]) {
            return;
        }
        if address[offset..offset + n].contains(&0) {
            break;
        }
        offset += n;
    }
    if !std::ffi::CStr::from_bytes_until_nul(&address)
        .ok().and_then(|s| s.to_str().ok()).is_some_and(is_achievements_update_url)
    {
        return;
    }
    let mut bytes = vec![0; size];
    if read(body, &mut bytes)
        && let Some(updates) = parse_progress_update(&bytes)
        && !updates.is_empty()
        && let Err(mpsc::TrySendError::Full(_)) = queue.try_send(updates)
    {
        tracing::warn!("offline achievement queue full, skipped an update");
    }
}

/// Fast URL gate for `https://achievements.xboxlive.com/users/<user>/achievements/<scid>/update`.
///
/// Accepts case-insensitive scheme and host plus optional `:443`, and rejects
/// query strings, fragments, empty segments, or unexpected paths.
pub fn is_achievements_update_url(url: &str) -> bool {
    if url.len() < 50 || url.contains('?') || url.contains('#') {
        return false;
    }
    let Some(rest) = strip_ascii_prefix(url, "https://") else {
        return false;
    };
    let Some((authority, path)) = rest.split_once('/') else {
        return false;
    };
    if !(authority.eq_ignore_ascii_case("achievements.xboxlive.com")
        || authority.eq_ignore_ascii_case("achievements.xboxlive.com:443"))
    {
        return false;
    }
    let mut parts = path.split('/');
    let Some("users") = parts.next() else {
        return false;
    };
    let Some(user) = parts.next() else {
        return false;
    };
    let Some("achievements") = parts.next() else {
        return false;
    };
    let Some(scid) = parts.next() else {
        return false;
    };
    let Some("update") = parts.next() else {
        return false;
    };
    if parts.next().is_some() {
        return false;
    }
    valid_path_segment(user) && valid_path_segment(scid)
}

fn strip_ascii_prefix<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        s.get(prefix.len()..)
    } else {
        None
    }
}

fn valid_path_segment(seg: &str) -> bool {
    !seg.is_empty()
        && seg != "."
        && seg != ".."
        && seg.bytes().all(|b| b.is_ascii_graphic() && b != b'\\' && b != b'?')
}

/// Parses an XSAPI `progressUpdate` JSON payload using a strict RFC 8259 parser.
///
/// Expects `{"action":"progressUpdate",...,"achievements":[{"id":"<N>","percentComplete":<P>}]}`.
/// Accepts string or numeric IDs, ignores IDs `0` or `> 4096`, and clamps percent to `0..=100`.
pub fn parse_progress_update(body: &[u8]) -> Option<Vec<(u32, u8)>> {
    if body.is_empty() || body.len() > MAX_PAYLOAD_BYTES {
        return None;
    }
    let text = std::str::from_utf8(body).ok()?;
    let root = json::parse(text).ok()?;
    let obj = root.as_object()?;
    let action = obj.get("action")?.as_str()?;
    if action != "progressUpdate" {
        return None;
    }
    let list = obj.get("achievements")?.as_array()?;
    let mut out = Vec::with_capacity(list.len());
    for item in list {
        let Some(entry) = item.as_object() else {
            continue;
        };
        let Some(id) = entry.get("id").and_then(parse_achievement_id) else {
            continue;
        };
        if id == 0 || id > MAX_ACHIEVEMENT_ID {
            continue;
        }
        let Some(pct) = entry.get("percentComplete").and_then(parse_percent) else {
            continue;
        };
        out.push((id, pct));
    }
    Some(out)
}

fn parse_achievement_id(val: &json::Value) -> Option<u32> {
    match val {
        json::Value::Str(s) => {
            if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            s.parse::<u32>().ok()
        }
        json::Value::Int(i) if *i >= 0 => u32::try_from(*i).ok(),
        json::Value::Float(f) if f.is_finite() && *f >= 0.0 && f.fract() == 0.0 => {
            (*f <= u32::MAX as f64).then_some(*f as u32)
        }
        _ => None,
    }
}

fn parse_percent(val: &json::Value) -> Option<u8> {
    match val {
        json::Value::Int(i) => Some((*i).clamp(0, 100) as u8),
        json::Value::Float(f) if f.is_finite() => {
            if *f <= 0.0 {
                Some(0)
            } else if *f >= 100.0 {
                Some(100)
            } else {
                // Floor below 100.0 so 99.6 never unlocks prematurely.
                Some(f.floor() as u8)
            }
        }
        _ => None,
    }
}

mod json {
    use std::collections::BTreeMap;

    const MAX_DEPTH: usize = 32;

    #[derive(Clone, Debug, PartialEq)]
    pub enum Value {
        Null,
        Bool(bool),
        Int(i64),
        Float(f64),
        Str(String),
        Array(Vec<Value>),
        Object(BTreeMap<String, Value>),
    }

    impl Value {
        pub fn as_object(&self) -> Option<&BTreeMap<String, Value>> {
            match self {
                Self::Object(map) => Some(map),
                _ => None,
            }
        }

        pub fn as_array(&self) -> Option<&[Value]> {
            match self {
                Self::Array(arr) => Some(arr),
                _ => None,
            }
        }

        pub fn as_str(&self) -> Option<&str> {
            match self {
                Self::Str(s) => Some(s.as_str()),
                _ => None,
            }
        }

    }

    pub fn parse(input: &str) -> Result<Value, ()> {
        let mut p = Parser {
            bytes: input.as_bytes(),
            pos: 0,
        };
        p.skip_ws();
        let val = p.parse_value(0)?;
        p.skip_ws();
        if p.pos != p.bytes.len() {
            return Err(());
        }
        Ok(val)
    }

    struct Parser<'a> {
        bytes: &'a [u8],
        pos: usize,
    }

    impl<'a> Parser<'a> {
        fn peek(&self) -> Option<u8> {
            self.bytes.get(self.pos).copied()
        }

        fn bump(&mut self) -> Option<u8> {
            let b = self.peek()?;
            self.pos += 1;
            Some(b)
        }

        fn skip_ws(&mut self) {
            while let Some(b) = self.peek() {
                if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                    self.pos += 1;
                } else {
                    break;
                }
            }
        }

        fn parse_value(&mut self, depth: usize) -> Result<Value, ()> {
            if depth > MAX_DEPTH {
                return Err(());
            }
            match self.peek().ok_or(())? {
                b'{' => self.parse_object(depth + 1),
                b'[' => self.parse_array(depth + 1),
                b'"' => self.parse_string().map(Value::Str),
                b't' => self.expect_literal(b"true", Value::Bool(true)),
                b'f' => self.expect_literal(b"false", Value::Bool(false)),
                b'n' => self.expect_literal(b"null", Value::Null),
                b'-' | b'0'..=b'9' => self.parse_number(),
                _ => Err(()),
            }
        }

        fn expect_literal(&mut self, lit: &[u8], val: Value) -> Result<Value, ()> {
            if self.bytes[self.pos..].starts_with(lit) {
                self.pos += lit.len();
                Ok(val)
            } else {
                Err(())
            }
        }

        fn parse_object(&mut self, depth: usize) -> Result<Value, ()> {
            self.pos += 1; // '{'
            self.skip_ws();
            let mut map = BTreeMap::new();
            if self.peek() == Some(b'}') {
                self.pos += 1;
                return Ok(Value::Object(map));
            }
            loop {
                self.skip_ws();
                if self.peek() != Some(b'"') {
                    return Err(());
                }
                let key = self.parse_string()?;
                self.skip_ws();
                if self.bump() != Some(b':') {
                    return Err(());
                }
                self.skip_ws();
                let val = self.parse_value(depth)?;
                map.insert(key, val);
                self.skip_ws();
                match self.bump() {
                    Some(b',') => continue,
                    Some(b'}') => return Ok(Value::Object(map)),
                    _ => return Err(()),
                }
            }
        }

        fn parse_array(&mut self, depth: usize) -> Result<Value, ()> {
            self.pos += 1; // '['
            self.skip_ws();
            let mut arr = Vec::new();
            if self.peek() == Some(b']') {
                self.pos += 1;
                return Ok(Value::Array(arr));
            }
            loop {
                self.skip_ws();
                arr.push(self.parse_value(depth)?);
                self.skip_ws();
                match self.bump() {
                    Some(b',') => continue,
                    Some(b']') => return Ok(Value::Array(arr)),
                    _ => return Err(()),
                }
            }
        }

        fn parse_string(&mut self) -> Result<String, ()> {
            if self.bump() != Some(b'"') {
                return Err(());
            }
            let mut out = String::new();
            while let Some(b) = self.peek() {
                if b == b'"' {
                    self.pos += 1;
                    return Ok(out);
                }
                if b < 0x20 {
                    return Err(());
                }
                if b == b'\\' {
                    self.pos += 1;
                    match self.bump().ok_or(())? {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000C}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let code = self.parse_hex4()?;
                            if (0xD800..=0xDBFF).contains(&code) {
                                if self.bump() != Some(b'\\') || self.bump() != Some(b'u') {
                                    return Err(());
                                }
                                let low = self.parse_hex4()?;
                                if !(0xDC00..=0xDFFF).contains(&low) {
                                    return Err(());
                                }
                                let combined = 0x10000
                                    + (((u32::from(code) - 0xD800) << 10)
                                        | (u32::from(low) - 0xDC00));
                                out.push(char::from_u32(combined).ok_or(())?);
                            } else if (0xDC00..=0xDFFF).contains(&code) {
                                return Err(());
                            } else {
                                out.push(char::from_u32(u32::from(code)).ok_or(())?);
                            }
                        }
                        _ => return Err(()),
                    }
                } else {
                    let start = self.pos;
                    while let Some(c) = self.peek() {
                        if c == b'"' || c == b'\\' || c < 0x20 {
                            break;
                        }
                        self.pos += 1;
                    }
                    let slice = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|_| ())?;
                    out.push_str(slice);
                }
            }
            Err(())
        }

        fn parse_hex4(&mut self) -> Result<u16, ()> {
            let mut val = 0u16;
            for _ in 0..4 {
                let b = self.bump().ok_or(())?;
                let d = match b {
                    b'0'..=b'9' => u16::from(b - b'0'),
                    b'a'..=b'f' => u16::from(b - b'a' + 10),
                    b'A'..=b'F' => u16::from(b - b'A' + 10),
                    _ => return Err(()),
                };
                val = (val << 4) | d;
            }
            Ok(val)
        }

        fn parse_number(&mut self) -> Result<Value, ()> {
            let start = self.pos;
            if self.peek() == Some(b'-') {
                self.pos += 1;
            }
            match self.peek().ok_or(())? {
                b'0' => {
                    self.pos += 1;
                    if matches!(self.peek(), Some(b'0'..=b'9')) {
                        return Err(()); // Leading zeros forbidden by RFC 8259.
                    }
                }
                b'1'..=b'9' => {
                    self.pos += 1;
                    while matches!(self.peek(), Some(b'0'..=b'9')) {
                        self.pos += 1;
                    }
                }
                _ => return Err(()),
            }
            let mut is_float = false;
            if self.peek() == Some(b'.') {
                is_float = true;
                self.pos += 1;
                if !matches!(self.peek(), Some(b'0'..=b'9')) {
                    return Err(());
                }
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            if matches!(self.peek(), Some(b'e' | b'E')) {
                is_float = true;
                self.pos += 1;
                if matches!(self.peek(), Some(b'+' | b'-')) {
                    self.pos += 1;
                }
                if !matches!(self.peek(), Some(b'0'..=b'9')) {
                    return Err(());
                }
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            let raw = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|_| ())?;
            if !is_float {
                if let Ok(i) = raw.parse::<i64>() {
                    return Ok(Value::Int(i));
                }
            }
            let f = raw.parse::<f64>().map_err(|_| ())?;
            if !f.is_finite() {
                return Err(());
            }
            Ok(Value::Float(f))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_exact_progress_requests_and_bounded_payloads() {
        let url = "https://achievements.xboxlive.com/users/local/achievements/game/update";
        assert!(is_achievements_update_url(url));
        assert!(!is_achievements_update_url(&format!("{url}?extra")));
        assert!(!is_achievements_update_url(&url.replace(".com/", ".com.example/")));
        assert!(parse_progress_update(&vec![0; MAX_PAYLOAD_BYTES + 1]).is_none());
        let body = br#"{"action":"progressUpdate","achievements":[{"id":"9","percentComplete":87.9},{"id":0,"percentComplete":100}]}"#;
        assert_eq!(parse_progress_update(body), Some(vec![(9, 87)]));
    }

    #[test]
    fn quiet_import_and_repeated_updates_do_not_replay_unlocks() {
        let mut p = Progress::default();
        assert!(p.apply(vec![(2, 100), (3, 7)], Duration::ZERO).is_empty());
        assert_eq!(p.apply(vec![(2, 50), (3, 100), (3, 100)], Duration::from_secs(60)), [3]);
        let mut loaded = Progress::decode(&p.encode()).unwrap();
        assert!(loaded.apply(vec![(2, 100), (3, 100)], Duration::ZERO).is_empty());
        assert!(Progress::decode(&format!("{HEADER}\ntrue\n3\t100\n3\t0")).is_none());
        assert!(Progress::decode("unknown").is_none());
    }
}
