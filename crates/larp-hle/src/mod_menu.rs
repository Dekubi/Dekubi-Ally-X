//! The Mod Menu / Cheats page of the one overlay (`larp_gpu::overlay`),
//! opened with F5: the Cheats tab's rows of Dekubi-Ally-X
//! (`ally-gpu` `host/menu.rs`, GPL-3.0-or-later), asked through
//! `larp_gpu::cheats_feed` and made by [`crate::title_cheats`]. It shares the
//! overlay's middle place with the settings menu, so only one shows at once.
//! Keys are the settings menu's actions (`crate::settings`): up and down pick,
//! left and right cycle, Enter applies, Escape or F5 closes; a pad's d-pad,
//! A and B do the same.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use larp_gpu::cheats_feed::{self, Cheat, Outcome};
use larp_gpu::overlay::{self, Band, Panel, Row, Span, Tone};

use crate::settings as menu;

/// `VK_F5`.
pub const VK_TOGGLE: u8 = 0x74;
/// This page's tab in the settings menu's tab bar (after its last tab).
pub const TAB_NAME: &str = "Mods";
/// Set by the settings menu when its tabs turn onto Mods; the next poll opens this page.
static ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Opens this page in the settings menu's place at the next poll (its Mods tab).
pub fn ask_open() {
    ASKED.store(true, std::sync::atomic::Ordering::Relaxed);
}
/// Whether the page is on offer: the `DEKUBI_CHEATS` switch (on unless `0`).
pub fn available() -> bool {
    cheats_feed::cheats_enabled()
}

const COLUMNS: u16 = 64;
/// Rows shown at once; the list scrolls past them.
const VISIBLE: usize = 14;
const REPEAT_AFTER: Duration = Duration::from_millis(350);
const REPEAT_EVERY: Duration = Duration::from_millis(90);
/// Longest the title is kept from the keys that closed the page.
const SWALLOW_MAX: Duration = Duration::from_secs(2);

const SUPER_JUMP: [&str; 4] = ["OFF", "2X", "4X", "8X"];
const SNOW: [&str; 4] = ["OFF", "GROUND", "SNOWFALL", "BLIZZARD"];
const TIME_SCALES: [(&str, f32); 6] = [
    ("100% (NORMAL)", 1.0),
    ("50% (SLOW)", 0.5),
    ("25% (BULLET)", 0.25),
    ("150% (FAST)", 1.5),
    ("200% (TURBO)", 2.0),
    ("10% (FREEZE)", 0.1),
];
const GRAVITIES: [(&str, f32); 5] = [
    ("NORMAL (-9.8)", -9.8),
    ("MOON (-1.62)", -1.62),
    ("LOW (-3.5)", -3.5),
    ("ZERO-G (0.0)", 0.0),
    ("REVERSE (+9.8)", 9.8),
];
const FOVS: [f32; 8] = [0.0, 50.0, 60.0, 70.0, 80.0, 90.0, 100.0, 110.0];

/// What a row does; its `usize` state (on/off, a step, an index) is `State::vals`.
#[derive(Clone, Copy)]
enum Kind {
    Toggle(fn(bool) -> Cheat),
    Action(Cheat),
    /// Cycles through `n` steps, each making the cheat.
    Steps(usize, fn(usize) -> Cheat),
    Vehicle,
    Weapon,
    Weather,
    Hour,
    Fov,
    LoadMod,
    /// Dekubi Online (`crate::online`): left/right public or private, Enter hosts.
    OnlineHost,
    OnlineJoin,
    OnlineLeave,
}

const fn toggle(label: &'static str, f: fn(bool) -> Cheat) -> (&'static str, Kind) {
    (label, Kind::Toggle(f))
}

const fn action(label: &'static str, c: Cheat) -> (&'static str, Kind) {
    (label, Kind::Action(c))
}

/// The page's rows, in the order of the Dekubi menu.
const ROWS: &[(&str, Kind)] = &[
    toggle("PLAYER: GOD MODE", Cheat::GodMode),
    action("PLAYER: HEAL TO FULL", Cheat::Heal),
    toggle("PLAYER: FORTIFIED OVERHEALTH", Cheat::FortifiedHealth),
    toggle("PLAYER: INVISIBLE", Cheat::Invisible),
    toggle("PLAYER: INFINITE STAMINA", Cheat::InfiniteStamina),
    toggle("PLAYER: INFINITE AMMO", Cheat::InfiniteAmmo),
    (
        "PLAYER: SUPER JUMP",
        Kind::Steps(4, |i| Cheat::SuperJump(i as u8)),
    ),
    action("PLAYER: ADD CASH", Cheat::AddCash),
    action("WANTED: CLEAR WANTED", Cheat::ClearWanted),
    toggle("WANTED: NEVER WANTED", Cheat::NeverWanted),
    action("WANTED: ADD +1 STAR", Cheat::WantedUp),
    action("WANTED: REMOVE -1 STAR", Cheat::WantedDown),
    toggle("WANTED: UNLOCK 6-STAR MAX", Cheat::UnlockSixStar),
    action("VEHICLE: REPAIR", Cheat::RepairVehicle),
    toggle("VEHICLE: GOD MODE", Cheat::VehicleGodMode),
    toggle("VEHICLE: NO GPS TRACKER", Cheat::NoVehicleTracker),
    action("VEHICLE: ROCKET BOOST", Cheat::VehicleBoost),
    action("VEHICLE: HOP / JUMP", Cheat::VehicleJump),
    action("VEHICLE: FLIP UPRIGHT", Cheat::FlipVehicle),
    action("VEHICLE: DELETE", Cheat::DeleteVehicle),
    ("SPAWN VEHICLE (WARP IN)", Kind::Vehicle),
    ("GIVE WEAPON (EQUIP)", Kind::Weapon),
    action("WORLD: NEXT WEATHER", Cheat::NextWeather),
    ("WORLD: SET WEATHER", Kind::Weather),
    (
        "WORLD: SNOW MODE",
        Kind::Steps(4, |i| Cheat::SetSnow(i as u8)),
    ),
    toggle("WORLD: CITY BLACKOUT", Cheat::CityBlackout),
    toggle("WORLD: FREEZE CLOCK", Cheat::FreezeTime),
    ("WORLD: SET CLOCK HOUR", Kind::Hour),
    (
        "WORLD: TIME SCALE",
        Kind::Steps(TIME_SCALES.len(), |i| {
            Cheat::SetTimeScale(TIME_SCALES[i].1.to_bits())
        }),
    ),
    (
        "WORLD: GRAVITY",
        Kind::Steps(GRAVITIES.len(), |i| {
            Cheat::SetGravity(GRAVITIES[i].1.to_bits())
        }),
    ),
    toggle("WORLD: REVEAL FULL MAP", Cheat::RevealMap),
    action("TELEPORT: TO WAYPOINT", Cheat::TeleportWaypoint),
    toggle("CAMERA: FREE-CAM", Cheat::FreeCam),
    action("CAMERA: TELEPORT TO CAM", Cheat::TeleportToFreeCam),
    ("CAMERA: LIVE FOV", Kind::Fov),
    action("CATALOGS: REFRESH LISTS", Cheat::RefreshCatalogs),
    ("ONLINE: HOST ROOM", Kind::OnlineHost),
    ("ONLINE: JOIN CODE FROM CLIPBOARD", Kind::OnlineJoin),
    ("ONLINE: LEAVE ROOM", Kind::OnlineLeave),
    ("MULTIPLAYER / MOD DLL", Kind::LoadMod),
];

struct State {
    open: bool,
    at: usize,
    vals: [usize; ROWS.len()],
    note: String,
    last: Option<Cheat>,
    held: u32,
    repeat: Option<(u32, Instant)>,
    swallow: Option<(u32, Instant)>,
}

static STATE: Mutex<State> = Mutex::new(State {
    open: false,
    at: 0,
    vals: {
        let mut v = [0; ROWS.len()];
        // The clock row starts at noon, as the Dekubi menu's.
        let mut i = 0;
        while i < ROWS.len() {
            if matches!(ROWS[i].1, Kind::Hour) {
                v[i] = 12;
            }
            i += 1;
        }
        v
    },
    note: String::new(),
    last: None,
    held: 0,
    repeat: None,
    swallow: None,
});

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether the page is shown.
pub fn is_open() -> bool {
    state().open
}

/// Loads a DLL by its path (`apps/larp`'s `mods.rs`' own path), `Err`: the Windows error.
pub type Loader = fn(&Path) -> Result<(), u32>;
static LOADER: OnceLock<Loader> = OnceLock::new();
static LOADED: Mutex<Option<HashSet<String>>> = Mutex::new(None);
static MOD_STATUS: Mutex<Option<String>> = Mutex::new(None);

/// Sets how the page loads its DLL.
pub fn set_loader(load: Loader) {
    let _ = LOADER.set(load);
}

/// Takes `name` (case ignored) for loading: false if it was taken before.
fn claim(set: &mut HashSet<String>, name: &str) -> bool {
    set.insert(name.to_ascii_lowercase())
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || "mod.dll".to_owned(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// Records that `path` is loaded already (by the start's mod loading), so the page never loads it again.
pub fn mark_loaded(path: &Path) {
    claim(
        LOADED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(HashSet::new),
        &file_name(path),
    );
}

fn mod_status() -> Option<String> {
    MOD_STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// `DEKUBI_MOD_DLL`, else `storymenu.dll` beside the program, as Dekubi-Ally-X looked.
fn resolve_mod_dll() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("DEKUBI_MOD_DLL").filter(|v| !v.is_empty()) {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Some(p);
        }
    }
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    [
        r"storymenu.dll",
        r"SunshineMenu-Larp\storymenu.dll",
        r"SunshineMenu\storymenu.dll",
        r"mods\storymenu.dll",
    ]
    .iter()
    .map(|rel| dir.join(rel))
    .find(|p| p.is_file())
}

/// Enter on the row: loads the DLL once, on a thread of its own; the row says how it went.
fn load_mod_dll() -> String {
    let Some(path) = resolve_mod_dll() else {
        return "NO MOD DLL: SET DEKUBI_MOD_DLL".into();
    };
    let Some(load) = LOADER.get().copied() else {
        return "NO LOADER".into();
    };
    let name = file_name(&path);
    let mut loaded = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    if !claim(loaded.get_or_insert_with(HashSet::new), &name) {
        return format!("{} ALREADY LOADED THIS RUN", name.to_ascii_uppercase());
    }
    drop(loaded);
    *MOD_STATUS.lock().unwrap_or_else(|e| e.into_inner()) = Some(format!("LOADING {name}..."));
    let shown = name.clone();
    let spawned = std::thread::Builder::new()
        .name("dekubi-mod-dll".into())
        .spawn(move || {
            let status = match load(&path) {
                Ok(()) => format!("LOADED {name}"),
                Err(code) => {
                    // A failed load may be tried again.
                    if let Some(set) = LOADED.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                        set.remove(&name.to_ascii_lowercase());
                    }
                    format!("FAILED {name}: WINDOWS ERROR {code}")
                }
            };
            *MOD_STATUS.lock().unwrap_or_else(|e| e.into_inner()) = Some(status);
        });
    if spawned.is_err() {
        return format!("COULD NOT START THE LOAD OF {shown}");
    }
    format!("LOADING {shown}...")
}

fn step(i: usize, n: usize, dir: isize) -> usize {
    (i as isize + dir).rem_euclid(n as isize) as usize
}

impl State {
    fn send(&mut self, cheat: Cheat) {
        cheats_feed::request_cheat(cheat);
        self.last = Some(cheat);
        self.note = match cheats_feed::last_cheat_outcome(cheat) {
            Some((outcome, msg)) => format!("{}: {}", tag(outcome, true), msg.to_ascii_uppercase()),
            None => format!("QUEUED: {}", cheat.label().to_ascii_uppercase()),
        };
    }

    /// Left or right (`dir`) on a row.
    fn cycle(&mut self, dir: isize) {
        let (_, kind) = ROWS[self.at];
        match kind {
            Kind::Steps(n, make) => {
                self.vals[self.at] = step(self.vals[self.at], n, dir);
                self.send(make(self.vals[self.at]));
            }
            Kind::Hour => {
                self.vals[self.at] = step(self.vals[self.at], 24, dir);
                self.send(Cheat::SetHour(self.vals[self.at] as u8));
            }
            Kind::Fov => {
                self.vals[self.at] = step(self.vals[self.at], FOVS.len(), dir);
                self.set_fov();
            }
            Kind::Vehicle => self.pick(cheats_feed::vehicles().len(), dir),
            Kind::Weapon => self.pick(cheats_feed::weapons().len(), dir),
            Kind::Weather => self.pick(cheats_feed::weathers().entries.len(), dir),
            Kind::OnlineHost => self.vals[self.at] = 1 - self.vals[self.at].min(1),
            Kind::Toggle(_) | Kind::Action(_) | Kind::LoadMod | Kind::OnlineJoin | Kind::OnlineLeave => self.apply(),
        }
    }

    fn pick(&mut self, n: usize, dir: isize) {
        if n > 0 {
            self.vals[self.at] = step(self.vals[self.at], n, dir);
        }
    }

    fn set_fov(&mut self) {
        let fov = FOVS[self.vals[self.at]];
        cheats_feed::set_camera_fov_override(fov);
        self.note = if fov <= 0.0 {
            "CAMERA FOV: NATIVE".into()
        } else {
            format!("CAMERA FOV: {fov:.0} DEG")
        };
    }

    /// Enter on a row.
    fn apply(&mut self) {
        let v = self.vals[self.at];
        match ROWS[self.at].1 {
            Kind::Toggle(make) => {
                self.vals[self.at] = 1 - v.min(1);
                self.send(make(self.vals[self.at] == 1));
            }
            Kind::Action(cheat) => self.send(cheat),
            Kind::Steps(n, make) => {
                self.vals[self.at] = (v + 1) % n;
                self.send(make(self.vals[self.at]));
            }
            Kind::Hour => self.send(Cheat::SetHour(v as u8)),
            Kind::Fov => {
                self.vals[self.at] = (v + 1) % FOVS.len();
                self.set_fov();
            }
            Kind::Vehicle => match cheats_feed::vehicles().get(v) {
                Some(e) => self.send(Cheat::SpawnVehicle {
                    hash: e.hash,
                    warp_in: true,
                }),
                None => self.note = "LOAD INTO WORLD OR PRESS REFRESH CATALOGS".into(),
            },
            Kind::Weapon => match cheats_feed::weapons().get(v) {
                Some(e) => self.send(Cheat::GiveWeapon {
                    hash: e.hash,
                    equip: true,
                }),
                None => self.note = "LOAD INTO WORLD OR PRESS REFRESH CATALOGS".into(),
            },
            Kind::LoadMod => self.note = load_mod_dll(),
            Kind::OnlineHost => {
                let nick = crate::online::nick();
                crate::online::host(&format!("{nick}'s room"), &nick, v == 0);
                self.note = "ONLINE: MAKING ROOM - ITS CODE GOES TO YOUR CLIPBOARD".into();
            }
            Kind::OnlineJoin => match crate::online::clipboard().as_deref().and_then(crate::online::code_in) {
                Some(code) => {
                    crate::online::join(&code, &crate::online::nick());
                    self.note = format!("ONLINE: JOINING {code}");
                }
                None => self.note = "ONLINE: COPY AN 8-CHARACTER ROOM CODE FIRST".into(),
            },
            Kind::OnlineLeave => {
                crate::online::leave();
                self.note = "ONLINE: LEFT THE ROOM".into();
            }
            Kind::Weather => match cheats_feed::weathers().entries.get(v) {
                Some(e) => self.send(Cheat::SetWeather {
                    index: e.index,
                    lock: false,
                }),
                None => self.note = "WEATHER CATALOG EMPTY - REFRESH IN WORLD".into(),
            },
        }
    }

    /// A row's value text, and whether it is on.
    fn value(&self, i: usize) -> (String, bool) {
        let v = self.vals[i];
        let on_off = |on: bool| ((if on { "ON" } else { "OFF" }).to_owned(), on);
        let cut = |s: &str, n: usize| format!("< {} >", s.chars().take(n).collect::<String>());
        let or_world = |s: Option<String>| s.unwrap_or_else(|| "(ENTER WORLD)".to_owned());
        match ROWS[i].1 {
            Kind::Toggle(_) => on_off(v == 1),
            Kind::Action(_) => ("[ENTER]".to_owned(), false),
            Kind::Steps(..) => {
                let text = match ROWS[i].0 {
                    "PLAYER: SUPER JUMP" => SUPER_JUMP[v].to_owned(),
                    "WORLD: SNOW MODE" => SNOW[v].to_owned(),
                    "WORLD: TIME SCALE" => TIME_SCALES[v].0.to_owned(),
                    _ => GRAVITIES[v].0.to_owned(),
                };
                (text, v != 0)
            }
            Kind::LoadMod => match (mod_status(), resolve_mod_dll()) {
                (Some(status), _) => {
                    let on = status.starts_with("LOADED");
                    (status, on)
                }
                (None, Some(path)) => (format!("[ENTER: {}]", file_name(&path)), false),
                (None, None) => ("(SET DEKUBI_MOD_DLL)".to_owned(), false),
            },
            Kind::OnlineHost => match crate::online::status() {
                Some(st) if !st.code.is_empty() => (format!("ROOM {} ({} MORE)", st.code, st.players.len()), true),
                _ => ((if v == 0 { "< PUBLIC >" } else { "< PRIVATE >" }).to_owned(), false),
            },
            Kind::OnlineJoin | Kind::OnlineLeave => match crate::online::status() {
                Some(st) => {
                    let s = st.state.to_ascii_uppercase();
                    let s = if st.state == "in room" { format!("IN ROOM, {} OTHERS", st.players.len()) } else { s };
                    (s.chars().take(30).collect(), st.state == "in room")
                }
                None => ("[ENTER]".to_owned(), false),
            },
            Kind::Hour => (format!("< {v:02}:00 >"), false),
            Kind::Fov => {
                let fov = FOVS[v];
                (
                    if fov <= 0.0 {
                        "NATIVE".to_owned()
                    } else {
                        format!("{fov:.0} DEG")
                    },
                    fov > 0.0,
                )
            }
            Kind::Vehicle => {
                let list = cheats_feed::vehicles();
                (
                    or_world(list.get(v).map(|e| cut(&e.display_label(), 20))),
                    !list.is_empty(),
                )
            }
            Kind::Weapon => {
                let list = cheats_feed::weapons();
                (
                    or_world(list.get(v).map(|e| cut(&e.name, 20))),
                    !list.is_empty(),
                )
            }
            Kind::Weather => {
                let cat = cheats_feed::weathers();
                (
                    or_world(cat.entries.get(v).map(|e| cut(&e.name, 18))),
                    !cat.entries.is_empty(),
                )
            }
        }
    }

    fn panel(&self) -> Panel {
        let span = |column: u16, text: String, tone: Tone| Span { column, text, tone };
        let row = |band: Band, spans: Vec<Span>| Row { band, spans };
        let right = |text: &str| COLUMNS.saturating_sub(text.chars().count() as u16 + 1);
        let mut rows = vec![
            row(
                Band::Title,
                vec![
                    span(2, "DEKUBI X  MOD MENU / CHEATS".into(), Tone::Heading),
                    span(right("[MODS]"), "[MODS]".into(), Tone::Value),
                    span(
                        right("LB/RB: SETTINGS TABS  [MODS]"),
                        "LB/RB: SETTINGS TABS".into(),
                        Tone::Dim,
                    ),
                ],
            ),
            row(
                Band::Plain,
                vec![span(
                    2,
                    "UP/DOWN PICK   LEFT/RIGHT CYCLE   ENTER APPLY   ESC CLOSE".into(),
                    Tone::Dim,
                )],
            ),
            row(Band::Rule, vec![]),
        ];
        let first = self
            .at
            .saturating_sub(VISIBLE / 2)
            .min(ROWS.len() - VISIBLE);
        for i in first..(first + VISIBLE).min(ROWS.len()) {
            let selected = i == self.at;
            let (value, on) = self.value(i);
            let tone = if on {
                Tone::Heading
            } else if selected {
                Tone::Text
            } else {
                Tone::Dim
            };
            rows.push(row(
                if selected {
                    Band::Selected
                } else {
                    Band::Plain
                },
                vec![
                    span(
                        2,
                        ROWS[i].0.into(),
                        if selected { Tone::Text } else { Tone::Dim },
                    ),
                    span(right(&value), value, tone),
                ],
            ));
        }
        rows.push(row(Band::Rule, vec![]));
        let status = self
            .last
            .and_then(cheats_feed::last_cheat_outcome)
            .map(|(o, m)| format!("{}: {}", tag(o, false), m.to_ascii_uppercase()));
        let status = status
            .filter(|s| !s.is_empty())
            .or_else(|| (!self.note.is_empty()).then(|| self.note.clone()))
            .unwrap_or_else(|| "READY: STORY-MODE CHEATS RUN NATIVELY ON THE GAME THREAD.".into());
        let tone = if status.starts_with("REFUSED") {
            Tone::Fixed
        } else {
            Tone::Value
        };
        rows.push(row(
            Band::Plain,
            vec![span(
                2,
                status.chars().take(usize::from(COLUMNS) - 4).collect(),
                tone,
            )],
        ));
        let cam = if cheats_feed::camera_hooked() {
            "ON"
        } else {
            "OFF"
        };
        let counts = format!(
            "CATALOGS: {} VEHICLES  {} WEAPONS   CAM HOOK: {cam}",
            cheats_feed::vehicles().len(),
            cheats_feed::weapons().len()
        );
        rows.push(row(Band::Plain, vec![span(2, counts, Tone::Dim)]));
        Panel {
            columns: COLUMNS,
            rows,
        }
    }

    fn show(&self) {
        overlay::show(self.panel().fit(COLUMNS));
    }

    fn close(&mut self, hold: bool, now: Instant) {
        self.open = false;
        menu::set_menu_open(false);
        cheats_feed::set_menu_open(false);
        self.repeat = None;
        self.swallow = hold.then_some((self.held, now + SWALLOW_MAX));
        overlay::hide();
    }
}

fn tag(outcome: Outcome, short: bool) -> &'static str {
    match (outcome, short) {
        (Outcome::Applied, true) => "OK",
        (Outcome::Applied, false) => "APPLIED",
        (Outcome::Waiting, true) => "QUEUED",
        (Outcome::Waiting, false) => "WAITING",
        (Outcome::Refused, _) => "REFUSED",
    }
}

/// The page's share of a poll: `held` is the settings menu's actions held
/// (`crate::settings`), `raw_vks` the keys held. True if the title is to get
/// no input from this poll; false leaves the poll to the settings menu.
pub fn input(held: u32, raw_vks: &[u8]) -> bool {
    input_at(held, raw_vks, Instant::now())
}

fn input_at(held: u32, raw_vks: &[u8], now: Instant) -> bool {
    if !available() {
        return false;
    }
    let mut s = state();
    let f5 = raw_vks.contains(&VK_TOGGLE);
    let all = held | if f5 { MOD_TOGGLE } else { 0 };
    let pressed = all & !s.held;
    s.held = all;
    let asked = ASKED.swap(false, std::sync::atomic::Ordering::Relaxed);
    if pressed & MOD_TOGGLE != 0 || (asked && !s.open) {
        if s.open {
            s.close(true, now);
            return true;
        }
        // One overlay: the settings menu gives way.
        menu::close_menu();
        s.open = true;
        menu::set_menu_open(true);
        cheats_feed::set_menu_open(true);
        s.note.clear();
        s.swallow = None;
        s.show();
        return true;
    }
    if !s.open {
        // Keys that closed the page stay from the title until they are up.
        return match s.swallow {
            Some((keys, until)) if now < until && all & keys != 0 => true,
            Some(_) => {
                s.swallow = None;
                false
            }
            None => false,
        };
    }
    if pressed & menu::TOGGLE != 0 {
        // F1/F10: on to the settings menu, which sees this press too.
        s.close(false, now);
        return false;
    }
    if pressed & menu::BACK != 0 {
        s.close(true, now);
        return true;
    }
    if pressed & (menu::PREV_PAGE | menu::NEXT_PAGE) != 0 {
        // LB / RB: the Mods tab's neighbours in the settings tab bar (RB wraps to the first).
        s.close(false, now);
        menu::open_from_mods(pressed & menu::NEXT_PAGE != 0);
        return true;
    }
    let mut act = pressed;
    let dirs = menu::UP | menu::DOWN | menu::LEFT | menu::RIGHT;
    match s.repeat {
        _ if pressed & dirs != 0 => {
            let d = pressed & dirs;
            s.repeat = Some((d & d.wrapping_neg(), now + REPEAT_AFTER));
        }
        Some((d, _)) if all & d == 0 => s.repeat = None,
        Some((d, at)) if now >= at => {
            act |= d;
            s.repeat = Some((d, now + REPEAT_EVERY));
        }
        _ => {}
    }
    if act != 0 {
        if act & menu::UP != 0 {
            s.at = step(s.at, ROWS.len(), -1);
        }
        if act & menu::DOWN != 0 {
            s.at = step(s.at, ROWS.len(), 1);
        }
        if act & menu::LEFT != 0 {
            s.cycle(-1);
        }
        if act & menu::RIGHT != 0 {
            s.cycle(1);
        }
        if act & menu::CONFIRM != 0 {
            s.apply();
        }
        s.show();
    }
    true
}

/// F5, as a bit of what is held (above the settings menu's actions).
const MOD_TOGGLE: u32 = 1 << 20;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_fit_the_window_and_start_at_noon() {
        assert!(ROWS.len() > VISIBLE);
        let hour = ROWS.iter().position(|r| matches!(r.1, Kind::Hour)).unwrap();
        assert_eq!(state().vals[hour], 12);
    }

    #[test]
    fn a_dll_is_claimed_once() {
        let mut set = HashSet::new();
        assert!(claim(&mut set, "StoryMenu.dll"));
        assert!(!claim(&mut set, "storymenu.DLL"), "the same name, any case");
        assert!(claim(&mut set, "other.dll"));
    }

    #[test]
    fn the_settings_mods_tab_opens_the_page_at_the_next_poll() {
        let now = Instant::now();
        ask_open();
        assert!(input_at(0, &[], now));
        assert!(is_open());
        state().close(false, now);
        assert!(!is_open());
        // Asked once: the poll after does not open it again.
        assert!(!input_at(0, &[], now));
        assert!(!is_open());
    }

    #[test]
    fn steps_wrap() {
        assert_eq!(step(0, 4, -1), 3);
        assert_eq!(step(3, 4, 1), 0);
    }

    #[test]
    fn every_step_row_has_its_names() {
        for (i, (label, kind)) in ROWS.iter().enumerate() {
            if let Kind::Steps(n, make) = kind {
                let mut s = State {
                    open: false,
                    at: i,
                    vals: [0; ROWS.len()],
                    note: String::new(),
                    last: None,
                    held: 0,
                    repeat: None,
                    swallow: None,
                };
                for v in 0..*n {
                    s.vals[i] = v;
                    assert!(!s.value(i).0.is_empty(), "{label} {v}");
                    let _ = make(v);
                }
            }
        }
    }
}
