//! The launcher window: what a double click on `Dekubi X.exe` shows (`DEKUBI_LAUNCHER=0`
//! starts the game at once, as before; `Dekubi X.exe launcher` shows it from a terminal).
//!
//! It edits the file the F1 menu saves (`dekubi-settings.txt`, the same `KEY=VALUE` lines
//! `play` reads at every start), so the window and the menu stay in step; lines it does not
//! own are kept. Play saves, precompiles if asked (the `preload` command as a child process,
//! its output shown as progress), then starts `Dekubi X.exe play <title>` and closes.

use std::cell::{Cell, RefCell};
use std::io::{BufRead, BufReader};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CLEARTYPE_QUALITY, CreateFontW, CreateSolidBrush, DEFAULT_CHARSET, DT_CENTER,
    DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW, EndPaint, FillRect, FrameRect, HBRUSH, HDC,
    HFONT, PAINTSTRUCT, SelectObject, SetBkColor, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::System::Console::{FreeConsole, GetConsoleProcessList};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows_sys::Win32::UI::Controls::{
    DRAWITEMSTRUCT, ICC_PROGRESS_CLASS, INITCOMMONCONTROLSEX, InitCommonControlsEx, ODS_DISABLED,
    ODS_FOCUS, ODS_SELECTED, PBM_SETBARCOLOR, PBM_SETBKCOLOR, PBM_SETPOS, PROGRESS_CLASS,
    SetScrollInfo, SetWindowTheme,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRect, BM_GETCHECK, BM_SETCHECK, BN_CLICKED, BS_AUTOCHECKBOX, BS_OWNERDRAW,
    CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL, CBS_DROPDOWNLIST, CreateWindowExW, DefWindowProcW,
    DestroyWindow, DispatchMessageW, GetMessageW, GetScrollInfo, GetWindowTextW, IDC_ARROW,
    IDYES, IsDialogMessageW, LoadCursorW, LoadIconW, MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MB_YESNO, MSG, MessageBoxW, PostMessageW,
    PostQuitMessage, RegisterClassW, SB_LINEDOWN, SB_LINEUP, SB_PAGEDOWN, SB_PAGEUP,
    SB_THUMBPOSITION, SB_THUMBTRACK, SB_VERT, SCROLLINFO, SIF_PAGE, SIF_POS, SIF_RANGE,
    SIF_TRACKPOS, SPI_GETWORKAREA, SW_ERASE, SW_INVALIDATE, SW_SCROLLCHILDREN, SW_SHOW,
    ScrollWindowEx, SendMessageW, SetWindowTextW, ShowWindow, SystemParametersInfoW,
    TranslateMessage, WM_APP, WM_CLOSE, WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLOREDIT,
    WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DRAWITEM, WM_MOUSEWHEEL, WM_PAINT,
    WM_SETFONT, WM_VSCROLL, WNDCLASSW, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS,
    WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

const GAME: &str = "game_scarlett_master.exe";
const SS_LEFT: u32 = 0;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

// The settings file's keys: the F1 menu's (`crates/ally-gpu/src/host/menu.rs`, read by
// `play::settings`), and two of the launcher's own.
const K_CONSOLE: &str = "DEKUBI_MENU_CONSOLE";
const K_RES: &str = "DEKUBI_MENU_RES";
const K_DLSS: &str = "DEKUBI_MENU_DLSS";
const K_S_RES: &str = "DEKUBI_MENU_S_RES";
const K_FRAMEGEN: &str = "DEKUBI_MENU_FRAMEGEN";
const K_FG_TYPE: &str = "DEKUBI_MENU_FG_TYPE";
const K_FPS: &str = "DEKUBI_MENU_FPS";
const K_RAYS: &str = "DEKUBI_BVH_BUILDER";
const K_PRECOMPILE: &str = "DEKUBI_LAUNCHER_PRECOMPILE";
const K_CHEATS: &str = "DEKUBI_CHEATS";
const K_RECOMP: &str = "DEKUBI_RECOMP";
const K_SKIP_INTRO: &str = "DEKUBI_SKIP_INTRO";
const K_MOD_DLL: &str = "DEKUBI_MOD_DLL";
const K_GAME: &str = "DEKUBI_LAUNCHER_GAME";
/// Dekubi X's Dynamic FPS (`ally_loader::dynamic_fps`).
const K_DYNFPS: &str = "DEKUBI_DYNAMIC_FPS";

/// (saved value, shown text) of each combo box; the first four are as the menu spells them.
const CONSOLES: [(&str, &str); 2] = [("series-x", "Series X"), ("series-s", "Series S")];
const RESOLUTIONS: [(&str, &str); 3] = [
    ("1440", "1440p"),
    ("1080to1440", "1080p to 1440p"),
    ("4k", "4K"),
];
const DLSS: [(&str, &str); 6] = [
    ("off", "Off"),
    ("dlaa", "DLAA"),
    ("quality", "Quality"),
    ("balanced", "Balanced"),
    ("performance", "Performance"),
    ("ultraperformance", "Ultra performance"),
];
const FRAMEGEN: [(&str, &str); 6] = [
    ("0", "Off"),
    ("2", "2x"),
    ("3", "3x"),
    ("4", "4x"),
    ("5", "5x"),
    ("6", "6x"),
];
const FG_TYPES: [(&str, &str); 6] = [
    ("auto", "Auto"),
    ("dlss", "DLSS"),
    ("fsr", "FSR 3"),
    ("fsr4", "FSR 4 (Experimental)"),
    ("anr", "ANR-FG (Any GPU)"),
    ("lsfg", "LSFG (Any GPU)"),
];
const FPS: [(&str, &str); 4] = [
    ("30", "30"),
    ("60", "60"),
    ("120", "120"),
    ("1000", "Unlimited"),
];
/// The Series S scene height of each DLSS mode (`play::S_SIZES`); 720 for the others.
const S_SIZES: [(&str, &str); 4] = [
    ("quality", "720"),
    ("balanced", "626"),
    ("performance", "540"),
    ("ultraperformance", "360"),
];
const DYNFPS: [(&str, &str); 3] = [
    ("10", "On (to 10 fps)"),
    ("5", "On (to 5 fps)"),
    ("off", "Off"),
];

const TABLES: [&[(&str, &str)]; 7] = [
    &CONSOLES,
    &RESOLUTIONS,
    &DLSS,
    &FRAMEGEN,
    &FG_TYPES,
    &FPS,
    &DYNFPS,
];
const LABELS: [&str; 7] = [
    "Console",
    "Resolution",
    "DLSS",
    "Frame generation",
    "Frame gen type",
    "Frame cap",
    "Dynamic FPS",
];
/// Where each combo starts when nothing is saved (an index into its table).
const DEFAULTS: [usize; 7] = [0, 0, 2, 0, 0, 3, 0];

// ---- The settings file (no Windows calls: tested below) ----

/// What the window shows: an index into each of `TABLES`, and the five check boxes.
#[derive(Clone, Debug, PartialEq)]
struct Choice {
    combos: [usize; 7],
    rays: bool,
    precompile: bool,
    cheats: bool,
    recomp: bool,
    skip_intro: bool,
}

/// `%LOCALAPPDATA%\DekubiX\dekubi-settings.txt`, or `dekubi-settings.txt` in `DEKUBI_HOME`:
/// where `play` reads and the F1 menu saves.
fn settings_file() -> Option<PathBuf> {
    let set = |name: &str| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    set("DEKUBI_HOME")
        .map(|home| home.join("dekubi-settings.txt"))
        .or_else(|| set("LOCALAPPDATA").map(|b| b.join("DekubiX").join("dekubi-settings.txt")))
}

/// The value of `key`: the last line that names it (as `play` reads), trimmed.
fn read_value(text: &str, key: &str) -> Option<String> {
    text.lines()
        .filter_map(|l| l.split_once('='))
        .rfind(|(k, _)| k.trim() == key)
        .map(|(_, v)| v.trim().to_owned())
}

/// `text` with each of `updates` written: over the first line of its key (later lines of
/// the same key go), else at the end. Comments and other keys are kept as they are.
fn merge(text: &str, updates: &[(&str, String)]) -> String {
    let eol = if text.is_empty() || text.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut done = vec![false; updates.len()];
    let mut out = String::new();
    for line in text.lines() {
        let key = line.split_once('=').map(|(k, _)| k.trim());
        match key.and_then(|k| updates.iter().position(|(n, _)| *n == k)) {
            Some(i) if done[i] => {}
            Some(i) => {
                done[i] = true;
                out.push_str(&format!("{}={}{eol}", updates[i].0, updates[i].1));
            }
            None => {
                out.push_str(line);
                out.push_str(eol);
            }
        }
    }
    for (i, (k, v)) in updates.iter().enumerate().filter(|(i, _)| !done[*i]) {
        let _ = i;
        out.push_str(&format!("{k}={v}{eol}"));
    }
    out
}

/// The window's choices from the saved file (the defaults of `play` where a key is missing
/// or has a value the window does not offer).
fn load(text: &str) -> Choice {
    let keys = [
        K_CONSOLE, K_RES, K_DLSS, K_FRAMEGEN, K_FG_TYPE, K_FPS, K_DYNFPS,
    ];
    let mut combos = DEFAULTS;
    for (i, key) in keys.iter().enumerate() {
        let saved = read_value(text, key);
        if let Some(n) = TABLES[i]
            .iter()
            .position(|(v, _)| Some(*v) == saved.as_deref())
        {
            combos[i] = n;
        }
    }
    Choice {
        combos,
        rays: read_value(text, K_RAYS).is_some_and(|v| v == "1"),
        precompile: read_value(text, K_PRECOMPILE).is_none_or(|v| v != "0"),
        cheats: read_value(text, K_CHEATS).is_none_or(|v| v != "0"),
        recomp: read_value(text, K_RECOMP).is_some_and(|v| v == "1"),
        skip_intro: read_value(text, K_SKIP_INTRO).is_some_and(|v| v == "1"),
    }
}

/// The lines the window owns, for `merge`.
fn updates(c: &Choice) -> Vec<(&'static str, String)> {
    let value = |i: usize| TABLES[i][c.combos[i]].0;
    let dlss = value(2);
    let s_res = S_SIZES
        .iter()
        .find(|(m, _)| *m == dlss)
        .map_or("720", |(_, h)| *h);
    vec![
        (K_CONSOLE, value(0).to_owned()),
        (K_RES, value(1).to_owned()),
        (K_DLSS, dlss.to_owned()),
        // The menu keeps the Series S picture and the DLSS mode matched.
        (K_S_RES, s_res.to_owned()),
        (K_FRAMEGEN, value(3).to_owned()),
        (K_FG_TYPE, value(4).to_owned()),
        (K_FPS, value(5).to_owned()),
        (K_DYNFPS, value(6).to_owned()),
        (K_RAYS, if c.rays { "1" } else { "" }.to_owned()),
        (
            K_PRECOMPILE,
            if c.precompile { "1" } else { "0" }.to_owned(),
        ),
        (K_CHEATS, if c.cheats { "1" } else { "0" }.to_owned()),
        (K_RECOMP, if c.recomp { "1" } else { "" }.to_owned()),
        (K_SKIP_INTRO, if c.skip_intro { "1" } else { "" }.to_owned()),
    ]
}

/// Summarizes the presenter's fps lines in a play log (`<fps> fps | ... focused=true | draws=<n>`).
fn summarize_play_log(log: &str) -> Option<String> {
    const MIN_PLAY_DRAWS: f64 = 100.0;
    const DIP_FPS: f64 = 15.0;
    let mut fps: Vec<f64> = log
        .lines()
        .filter_map(|line| {
            let (head, rest) = line.split_once(" fps | ")?;
            if !rest.contains("focused=true") {
                return None;
            }
            let draws: f64 = rest
                .split_once("draws=")?
                .1
                .split(|c: char| !c.is_ascii_digit() && c != '.')
                .next()?
                .parse()
                .ok()?;
            if draws < MIN_PLAY_DRAWS {
                return None;
            }
            head.rsplit(' ').next()?.parse().ok()
        })
        .collect();
    if fps.is_empty() {
        return None;
    }
    fps.sort_by(f64::total_cmp);
    let n = fps.len();
    let median = fps[n / 2];
    let p10 = fps[n / 10];
    let dips = fps.iter().filter(|&&f| f < DIP_FPS).count() as f64 * 100.0 / n as f64;
    Some(format!(
        "Last run: {median:.1} fps median  •  {p10:.1} p10  •  {dips:.0}% under {DIP_FPS:.0} fps"
    ))
}

/// Reads the newest play log beside the exe (or in `%LOCALAPPDATA%\DekubiX\logs`) for the Last Run card.
fn last_run_line() -> String {
    let mut dirs = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        dirs.push(dir.join("logs"));
        dirs.push(dir.join("_autotest").join("logs"));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(local).join("DekubiX").join("logs"));
    }
    let newest = dirs
        .into_iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flatten()
        .filter_map(Result::ok)
        .filter(|e| {
            let name = e.file_name();
            let s = name.to_string_lossy();
            (s.starts_with("play-") || s.starts_with("dekubi-x-play-")) && s.ends_with(".log")
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .max_by_key(|(m, _)| *m)
        .map(|(_, p)| p);
    if let Some(path) = newest
        && let Ok(bytes) = std::fs::read(&path)
        && let Some(line) = summarize_play_log(&String::from_utf8_lossy(&bytes))
    {
        return line;
    }
    "Last run: no play log yet (stats appear here after your first session)".to_owned()
}

/// The percentage a line of `preload`'s output tells, if it tells one: "(79 %, 84 % of
/// bytes)" of the translation, or "N of M" of the warm-up ("24000 of 31000, 40 s",
/// "250 of 900 in the library").
fn parse_progress(line: &str) -> Option<u32> {
    if let Some((_, rest)) = line.split_once(" (")
        && let Some((percent, _)) = rest.split_once(" %")
        && let Ok(p) = percent.trim().parse::<u32>()
    {
        return Some(p.min(100));
    }
    let (before, after) = line.split_once(" of ")?;
    let done: u64 = before.rsplit(' ').next()?.parse().ok()?;
    let all: u64 = after
        .split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()?;
    (all > 0).then(|| (done * 100 / all).min(100) as u32)
}

/// What `preload` is run with besides this process's own environment: the saved switches
/// (the translations depend on them, as `play::preload` runs it after `prepare` set them).
fn preload_env(text: &str) -> Vec<(String, Option<String>)> {
    let mut env: Vec<(String, Option<String>)> = Vec::new();
    for (k, v) in text.lines().filter_map(|l| l.split_once('=')) {
        let (k, v) = (k.trim(), v.trim());
        if !k.starts_with("DEKUBI_")
            || k.starts_with("DEKUBI_MENU_")
            || k == K_GAME
            || k == K_PRECOMPILE
        {
            continue;
        }
        env.retain(|(n, _)| n != k);
        env.push((k.to_owned(), (!v.is_empty()).then(|| v.to_owned())));
    }
    if read_value(text, K_CONSOLE).as_deref() != Some("series-s") {
        match read_value(text, K_RES).as_deref() {
            Some("1080to1440") => env.push(("DEKUBI_RENDER_1080P".into(), Some("1".into()))),
            Some("4k") => {}
            _ => env.push(("DEKUBI_NATIVE_1440P".into(), Some("1".into()))),
        }
    }
    env
}

// ---- The window ----

// Dekubi green emerald dark theme (#00E676 accent on #0A1410 obsidian dark).
const BG: u32 = 0x0010_140A; // 0x00BBGGRR: #0A1410 deep obsidian emerald
const SURFACE: u32 = 0x001A_2011; // 0x00BBGGRR: #11201A elevated card surface
const BTN_BG: u32 = 0x0020_2714; // 0x00BBGGRR: #142720 secondary button fill
const BTN_DOWN: u32 = 0x002E_381D; // 0x00BBGGRR: #1D382E secondary button pressed
const BORDER: u32 = 0x002C_3A1E; // 0x00BBGGRR: #1E3A2C subtle emerald border
const BTN_BORDER: u32 = 0x003C_4D28; // 0x00BBGGRR: #284D3C button outline
const FG: u32 = 0x00EC_F5E6; // 0x00BBGGRR: #E6F5EC crisp emerald-tinted white
const MUTED: u32 = 0x0096_A886; // 0x00BBGGRR: #86A896 muted emerald-gray
const EMERALD: u32 = 0x0076_E600; // 0x00BBGGRR: #00E676 Dekubi emerald accent
const EMERALD_DOWN: u32 = 0x0064_C800; // 0x00BBGGRR: #00C864 emerald pressed
const EMERALD_DIM: u32 = 0x0026_3318; // 0x00BBGGRR: #183326 emerald disabled
const DARK_INK: u32 = 0x000D_1207; // 0x00BBGGRR: #07120D text on emerald button
const WM_LINE: u32 = WM_APP + 1; // lparam: a Box<String> of preload's output
const WM_DONE: u32 = WM_APP + 2; // wparam: 1 if preload ended well
const WM_UPDATE: u32 = WM_APP + 3; // lparam: a Box<(String, String)> of a newer release's tag and page

const MAIN_W: i32 = 520;
const MAIN_H: i32 = 660;
const CARD1_RECT: RECT = RECT {
    left: 20,
    top: 76,
    right: 500,
    bottom: 332,
};
const CARD2_RECT: RECT = RECT {
    left: 20,
    top: 344,
    right: 500,
    bottom: 438,
};
const CARD3_RECT: RECT = RECT {
    left: 20,
    top: 448,
    right: 500,
    bottom: 488,
};

const ID_COMBO: i32 = 101; // + 0..6
const ID_CHECK: i32 = 111; // + 0..4
const ID_PLAY: i32 = 131;
const ID_PRECOMPILE: i32 = 132;
const ID_QUIT: i32 = 133;
const ID_LOCATE: i32 = 134;
const ID_PAGEFILE: i32 = 136;
const ID_MOD_DLL: i32 = 137;

/// The controls, kept for the window procedure (the one thread that has a window).
#[derive(Clone, Copy)]
struct Ui {
    combos: [HWND; 7],
    checks: [HWND; 5],
    last_run: HWND,
    status: HWND,
    bar: HWND,
    buttons: [HWND; 4],
    font_title: HFONT,
    font_sub: HFONT,
    font_body: HFONT,
    font_bold: HFONT,
}

/// What a precompile in progress needs.
#[derive(Default)]
struct Run {
    child: Option<Arc<Mutex<Child>>>,
    play_after: bool,
    game: Option<PathBuf>,
}

thread_local! {
    static UI: Cell<Option<Ui>> = const { Cell::new(None) };
    static BRUSH: Cell<HBRUSH> = const { Cell::new(std::ptr::null_mut()) };
    static SURFACE_BRUSH: Cell<HBRUSH> = const { Cell::new(std::ptr::null_mut()) };
    static RUN: RefCell<Run> = RefCell::new(Run::default());
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Primary monitor's usable work area (excluding taskbar).
unsafe fn work_area() -> RECT {
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 1280,
        bottom: 720,
    };
    unsafe {
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut rc).cast(), 0);
    }
    rc
}

/// Top-left position that centers a window of `(w, h)` inside the work area.
unsafe fn centered_pos(w: i32, h: i32) -> (i32, i32) {
    let wa = unsafe { work_area() };
    let x = wa.left + ((wa.right - wa.left - w) / 2).max(0);
    let y = wa.top + ((wa.bottom - wa.top - h) / 2).max(0);
    (x, y)
}

/// Enables Windows 10/11 dark titlebar, caption color, and emerald border where supported.
unsafe fn apply_dark_frame(hwnd: HWND) {
    let dark: i32 = 1;
    let caption = BG;
    let border = BORDER;
    unsafe {
        // 20: DWMWA_USE_IMMERSIVE_DARK_MODE, 34: DWMWA_BORDER_COLOR, 35: DWMWA_CAPTION_COLOR.
        DwmSetWindowAttribute(hwnd, 20, (&raw const dark).cast(), 4);
        DwmSetWindowAttribute(hwnd, 35, (&raw const caption).cast(), 4);
        DwmSetWindowAttribute(hwnd, 34, (&raw const border).cast(), 4);
    }
}

/// Creates a ClearType Segoe UI font of the given pixel height and weight.
unsafe fn make_font(height: i32, weight: i32) -> HFONT {
    unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            u32::from(DEFAULT_CHARSET),
            0,
            0,
            u32::from(CLEARTYPE_QUALITY),
            0,
            wide("Segoe UI").as_ptr(),
        )
    }
}

/// Draws a flat emerald-themed owner-drawn button (`Play`/`Save` as primary, others secondary).
unsafe fn draw_button(dis: &DRAWITEMSTRUCT, primary: bool, font: HFONT) {
    let pressed = dis.itemState & ODS_SELECTED != 0;
    let disabled = dis.itemState & ODS_DISABLED != 0;
    let focused = dis.itemState & ODS_FOCUS != 0;
    let (fill, outline, ink) = if primary {
        if disabled {
            (EMERALD_DIM, BORDER, MUTED)
        } else if pressed {
            (EMERALD_DOWN, EMERALD, DARK_INK)
        } else {
            (EMERALD, EMERALD, DARK_INK)
        }
    } else if disabled {
        (SURFACE, BORDER, MUTED)
    } else if pressed {
        (BTN_DOWN, EMERALD, FG)
    } else if focused {
        (BTN_BG, EMERALD, FG)
    } else {
        (BTN_BG, BTN_BORDER, FG)
    };
    unsafe {
        let bg = CreateSolidBrush(fill);
        let br = CreateSolidBrush(outline);
        FillRect(dis.hDC, &dis.rcItem, bg);
        FrameRect(dis.hDC, &dis.rcItem, br);
        DeleteObject(bg);
        DeleteObject(br);

        let mut buf = [0u16; 64];
        let len = GetWindowTextW(dis.hwndItem, buf.as_mut_ptr(), buf.len() as i32);
        let old = if !font.is_null() {
            SelectObject(dis.hDC, font)
        } else {
            std::ptr::null_mut()
        };
        SetBkMode(dis.hDC, TRANSPARENT as i32);
        SetTextColor(dis.hDC, ink);
        let mut rc = dis.rcItem;
        if pressed {
            rc.top += 1;
            rc.bottom += 1;
        }
        DrawTextW(
            dis.hDC,
            buf.as_ptr(),
            len,
            &mut rc,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        if !old.is_null() {
            SelectObject(dis.hDC, old);
        }
    }
}

/// Paints the dark obsidian header and card surfaces on the main launcher window.
unsafe fn paint_main(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    if hdc.is_null() {
        return;
    }
    unsafe {
        // Emerald left accent stripe in the header.
        let accent = CreateSolidBrush(EMERALD);
        let stripe = RECT {
            left: 20,
            top: 16,
            right: 24,
            bottom: 54,
        };
        FillRect(hdc, &stripe, accent);
        DeleteObject(accent);

        // Header divider line.
        let border_br = CreateSolidBrush(BORDER);
        let rule = RECT {
            left: 20,
            top: 64,
            right: MAIN_W - 20,
            bottom: 65,
        };
        FillRect(hdc, &rule, border_br);

        // Card surfaces.
        let surf = SURFACE_BRUSH.get();
        for card in [CARD1_RECT, CARD2_RECT, CARD3_RECT] {
            FillRect(hdc, &card, surf);
            FrameRect(hdc, &card, border_br);
        }
        DeleteObject(border_br);

        if let Some(ui) = UI.get() {
            SetBkMode(hdc, TRANSPARENT as i32);
            let old = SelectObject(hdc, ui.font_title);
            SetTextColor(hdc, FG);
            let title = wide("DEKUBI X");
            let mut trc = RECT {
                left: 34,
                top: 13,
                right: MAIN_W - 20,
                bottom: 39,
            };
            DrawTextW(hdc, title.as_ptr(), -1, &mut trc, DT_SINGLELINE);

            SelectObject(hdc, ui.font_sub);
            SetTextColor(hdc, MUTED);
            let sub = wide(&format!(
                "v{}   •   Xbox Series X|S on Windows   •   F1 Settings · F5 Mod Menu",
                env!("CARGO_PKG_VERSION")
            ));
            let mut src = RECT {
                left: 34,
                top: 39,
                right: MAIN_W - 20,
                bottom: 57,
            };
            DrawTextW(hdc, sub.as_ptr(), -1, &mut src, DT_SINGLELINE);
            SelectObject(hdc, old);
        }
        EndPaint(hwnd, &ps);
    }
}

fn message(owner: HWND, text: &str) {
    // SAFETY: NUL-terminated strings that outlive the call.
    unsafe {
        MessageBoxW(
            owner,
            wide(text).as_ptr(),
            wide("Dekubi X").as_ptr(),
            MB_OK | MB_ICONERROR,
        )
    };
}

/// A double click opens a console for this process alone: close it before the window shows.
fn free_console_if_alone() {
    let mut list = [0u32; 1];
    // SAFETY: a one-entry buffer, its length passed.
    if unsafe { GetConsoleProcessList(list.as_mut_ptr(), 1) } == 1 {
        // SAFETY: no arguments; this process's console only.
        unsafe { FreeConsole() };
    }
}

/// Shows the launcher and returns when it closes.
pub fn run() -> Result<()> {
    free_console_if_alone();
    // SAFETY: plain Win32 window set-up on this thread; every pointer passed is to a value
    // that outlives its call, and the window procedure is `wndproc` below.
    unsafe {
        let icc = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_PROGRESS_CLASS,
        };
        InitCommonControlsEx(&icc);
        let instance = GetModuleHandleW(std::ptr::null());
        let brush = CreateSolidBrush(BG);
        BRUSH.set(brush);
        let surf_brush = CreateSolidBrush(SURFACE);
        SURFACE_BRUSH.set(surf_brush);
        let class = wide("DekubiXLauncher");
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            // The exe's icon resource 1 (dekubi.rc).
            hIcon: LoadIconW(instance, std::ptr::without_provenance(1)),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: brush,
            lpszMenuName: std::ptr::null(),
            lpszClassName: class.as_ptr(),
        };
        anyhow::ensure!(
            RegisterClassW(&wc) != 0,
            "registering the launcher window class"
        );

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let mut frame = RECT {
            left: 0,
            top: 0,
            right: MAIN_W,
            bottom: MAIN_H,
        };
        AdjustWindowRect(&mut frame, style, 0);
        let (win_w, win_h) = (frame.right - frame.left, frame.bottom - frame.top);
        let (win_x, win_y) = centered_pos(win_w, win_h);
        let title = wide(&format!("Dekubi X {}", env!("CARGO_PKG_VERSION")));
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            style,
            win_x,
            win_y,
            win_w,
            win_h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        anyhow::ensure!(!hwnd.is_null(), "creating the launcher window");
        apply_dark_frame(hwnd);

        let saved = settings_file()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .unwrap_or_default();
        build_controls(hwnd, instance, &load(&saved));
        ShowWindow(hwnd, SW_SHOW);
        if crate::update::asked(read_value(&saved, "update_check").as_deref()) {
            let target = hwnd as usize;
            std::thread::spawn(move || {
                if let Some(found) = crate::update::newer() {
                    let boxed = Box::into_raw(Box::new(found));
                    // SAFETY: the window frees the box on `WM_UPDATE`.
                    PostMessageW(target as HWND, WM_UPDATE, 0, boxed as LPARAM);
                }
            });
        }

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if IsDialogMessageW(more_window().unwrap_or(hwnd), &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    Ok(())
}

/// # Safety
/// `parent` is the launcher window and `instance` this program's module.
unsafe fn build_controls(parent: HWND, instance: *mut std::ffi::c_void, choice: &Choice) {
    // SAFETY: the caller's guarantee; strings are NUL-terminated and outlive each call.
    unsafe {
        let font_title = make_font(-22, 600);
        let font_sub = make_font(-13, 400);
        let font_body = make_font(-15, 400);
        let font_bold = make_font(-15, 600);
        let make =
            |class: *const u16, text: &str, style: u32, id: i32, x: i32, y: i32, w: i32, h: i32| {
                let hwnd = CreateWindowExW(
                    0,
                    class,
                    wide(text).as_ptr(),
                    WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | style,
                    x,
                    y,
                    w,
                    h,
                    parent,
                    id as usize as *mut _,
                    instance,
                    std::ptr::null(),
                );
                SendMessageW(hwnd, WM_SETFONT, font_body as WPARAM, 1);
                hwnd
            };
        let (label, combo, button) = (wide("STATIC"), wide("COMBOBOX"), wide("BUTTON"));
        let dark_cfd = wide("DarkMode_CFD");
        let none = [0u16];
        let mut ui = Ui {
            combos: [std::ptr::null_mut(); 7],
            checks: [std::ptr::null_mut(); 5],
            last_run: std::ptr::null_mut(),
            status: std::ptr::null_mut(),
            bar: std::ptr::null_mut(),
            buttons: [std::ptr::null_mut(); 4],
            font_title,
            font_sub,
            font_body,
            font_bold,
        };
        for i in 0..7 {
            let y = CARD1_RECT.top + 14 + 34 * i as i32;
            make(label.as_ptr(), LABELS[i], SS_LEFT, 0, 36, y + 4, 194, 22);
            let c = make(
                combo.as_ptr(),
                "",
                CBS_DROPDOWNLIST as u32 | WS_VSCROLL | WS_TABSTOP,
                ID_COMBO + i as i32,
                234,
                y,
                250,
                220,
            );
            SetWindowTheme(c, dark_cfd.as_ptr(), std::ptr::null());
            for (_, shown) in TABLES[i] {
                SendMessageW(c, CB_ADDSTRING, 0, wide(shown).as_ptr() as LPARAM);
            }
            SendMessageW(c, CB_SETCURSEL, choice.combos[i], 0);
            ui.combos[i] = c;
        }
        let checks = [
            ("Ray tracing", choice.rays, 36, 0),
            ("Precompile shaders", choice.precompile, 36, 1),
            ("Mod Menu / Cheats (F5)", choice.cheats, 36, 2),
            ("Native Rust recomps", choice.recomp, 264, 0),
            ("Skip intro videos", choice.skip_intro, 264, 1),
        ];
        for (i, (text, on, x, row)) in checks.into_iter().enumerate() {
            let c = make(
                button.as_ptr(),
                text,
                BS_AUTOCHECKBOX as u32 | WS_TABSTOP,
                ID_CHECK + i as i32,
                x,
                CARD2_RECT.top + 11 + 26 * row,
                220,
                22,
            );
            SendMessageW(c, BM_SETCHECK, usize::from(on), 0);
            // Unthemed, so WM_CTLCOLORBTN's light text shows on the dark card surface.
            SetWindowTheme(c, none.as_ptr(), none.as_ptr());
            ui.checks[i] = c;
        }
        ui.last_run = make(
            label.as_ptr(),
            &last_run_line(),
            SS_LEFT,
            0,
            34,
            CARD3_RECT.top + 11,
            MAIN_W - 68,
            20,
        );
        SendMessageW(ui.last_run, WM_SETFONT, font_sub as WPARAM, 1);
        ui.status = make(
            label.as_ptr(),
            &status_for_choice(choice, commit_limit_gb(), gpu_vram_bytes()),
            SS_LEFT,
            0,
            20,
            498,
            MAIN_W - 40,
            38,
        );
        ui.bar = make(PROGRESS_CLASS, "", 0, 0, 20, 542, MAIN_W - 40, 12);
        SetWindowTheme(ui.bar, none.as_ptr(), none.as_ptr());
        SendMessageW(ui.bar, PBM_SETBKCOLOR, 0, SURFACE as LPARAM);
        SendMessageW(ui.bar, PBM_SETBARCOLOR, 0, EMERALD as LPARAM);

        // Row 1: Primary Play button + Precompile + More settings.
        ui.buttons[0] = make(
            button.as_ptr(),
            "Play",
            BS_OWNERDRAW as u32 | WS_TABSTOP,
            ID_PLAY,
            20,
            566,
            224,
            36,
        );
        ui.buttons[1] = make(
            button.as_ptr(),
            "Precompile",
            BS_OWNERDRAW as u32 | WS_TABSTOP,
            ID_PRECOMPILE,
            254,
            566,
            110,
            36,
        );
        make(
            button.as_ptr(),
            "More settings...",
            BS_OWNERDRAW as u32 | WS_TABSTOP,
            ID_MORE,
            374,
            566,
            126,
            36,
        );
        // Row 2: Locate game + Mod DLL (e.g. SunshineMenu storymenu.dll) + Pagefile + Quit.
        ui.buttons[2] = make(
            button.as_ptr(),
            "Locate game...",
            BS_OWNERDRAW as u32 | WS_TABSTOP,
            ID_LOCATE,
            20,
            610,
            126,
            32,
        );
        make(
            button.as_ptr(),
            "Mod DLL...",
            BS_OWNERDRAW as u32 | WS_TABSTOP,
            ID_MOD_DLL,
            154,
            610,
            114,
            32,
        );
        make(
            button.as_ptr(),
            "Pagefile",
            BS_OWNERDRAW as u32 | WS_TABSTOP,
            ID_PAGEFILE,
            276,
            610,
            106,
            32,
        );
        ui.buttons[3] = make(
            button.as_ptr(),
            "Quit",
            BS_OWNERDRAW as u32 | WS_TABSTOP,
            ID_QUIT,
            390,
            610,
            110,
            32,
        );
        UI.set(Some(ui));
        let _ = parent;
    }
}

/// What the controls show now.
fn read_choice(ui: &Ui) -> Choice {
    // SAFETY: messages to this window's own controls.
    let (combos, check) = unsafe {
        let combos: [usize; 7] = std::array::from_fn(|i| {
            let n = SendMessageW(ui.combos[i], CB_GETCURSEL, 0, 0);
            usize::try_from(n)
                .unwrap_or(DEFAULTS[i])
                .min(TABLES[i].len() - 1)
        });
        (combos, |i: usize| {
            SendMessageW(ui.checks[i], BM_GETCHECK, 0, 0) == 1
        })
    };
    Choice {
        combos,
        rays: check(0),
        precompile: check(1),
        cheats: check(2),
        recomp: check(3),
        skip_intro: check(4),
    }
}

fn set_text(hwnd: HWND, text: &str) {
    // SAFETY: a NUL-terminated string, copied by the call.
    unsafe { SetWindowTextW(hwnd, wide(text).as_ptr()) };
}

fn set_busy(ui: &Ui, busy: bool) {
    for b in &ui.buttons[..2] {
        // SAFETY: this window's own controls.
        unsafe { EnableWindow(*b, i32::from(!busy)) };
    }
}

/// The title: beside this program, in a `Dekubi Ally X` folder beside it (as `play::prepare`
/// looks), or the one picked before; else the user picks it.
fn find_game(owner: HWND, settings_text: &str) -> Option<(PathBuf, bool)> {
    let here = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let saved = read_value(settings_text, K_GAME).map(PathBuf::from);
    let found = [
        Some(here.join(GAME)),
        Some(here.join("Dekubi Ally X").join(GAME)),
        saved,
    ]
    .into_iter()
    .flatten()
    .find(|p| p.is_file());
    if let Some(game) = found {
        return Some((game, false));
    }
    // Then the folders under this program's, a few levels down.
    if let Some(game) = scan_for_game(&here, SCAN_DEPTH) {
        return Some((game, true));
    }
    message(
        owner,
        &format!(
            "No {GAME} beside this program ({}), or in a `Dekubi Ally X` folder beside it.\n\nPick it in the next window.",
            here.display()
        ),
    );
    pick_game(owner).map(|p| (p, true))
}

/// How many folder levels under this program's `scan_for_game` looks.
const SCAN_DEPTH: usize = 4;

/// The first `game_scarlett_master.exe` in `root` or its sub-folders, down to
/// `depth` levels, nearest first (build, cache and version-control folders left out).
fn scan_for_game(root: &Path, depth: usize) -> Option<PathBuf> {
    let mut level = vec![root.to_path_buf()];
    for _ in 0..=depth {
        let mut next = Vec::new();
        for dir in &level {
            let Ok(entries) = std::fs::read_dir(dir) else {
                continue;
            };
            let mut dirs = Vec::new();
            for entry in entries.flatten() {
                let path = entry.path();
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if kind.is_file() && entry.file_name().eq_ignore_ascii_case(GAME) {
                    return Some(path);
                }
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if kind.is_dir()
                    && !matches!(
                        name.as_str(),
                        "target" | ".git" | "node_modules" | "cache" | "cache-vn"
                    )
                {
                    dirs.push(path);
                }
            }
            dirs.sort();
            next.extend(dirs);
        }
        if next.is_empty() {
            break;
        }
        level = next;
    }
    None
}

/// "Locate game...": scans the folders under this program's, then lets the
/// player pick the file; the one found is saved for the next start.
fn on_locate(hwnd: HWND) {
    let Some(ui) = UI.get() else { return };
    if RUN.with_borrow(|r| r.child.is_some()) {
        return;
    }
    set_text(ui.status, "Looking for the game in the folders here...");
    let here = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    let found = here
        .as_deref()
        .and_then(|h| scan_for_game(h, SCAN_DEPTH))
        .or_else(|| pick_game(hwnd));
    let Some(game) = found else {
        set_text(ui.status, "No game picked.");
        return;
    };
    if let Some(file) = settings_file() {
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let _ = std::fs::create_dir_all(file.parent().unwrap_or(Path::new(".")));
        let _ = std::fs::write(&file, merge(&text, &[(K_GAME, game.display().to_string())]));
    }
    set_text(ui.status, &format!("Game: {}", game.display()));
}

/// Windows' commit limit (RAM plus page file) in GB, if it could be asked.
fn commit_limit_gb() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: a zeroed MEMORYSTATUSEX with its length set, filled by the call.
    unsafe {
        let mut status: MEMORYSTATUSEX = std::mem::zeroed();
        status.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        (GlobalMemoryStatusEx(&mut status) != 0).then_some(status.ullTotalPageFile >> 30)
    }
}

/// The game commits ~30 GB; under a 64 GB commit limit the shader compiles wait for
/// memory and what they draw is skipped (black or missing objects) until made.
const COMMIT_WANTED_GB: u64 = 64;

/// Cards with at most 8 GiB of dedicated VRAM warn on 4x+ DLSS Frame Generation
/// (`mandy a45f8d299`).
const FG_WARN_MAX_VRAM_BYTES: u64 = 8 << 30;

/// Largest dedicated GPU video memory reported in Windows' Display adapter class
/// registry keys (`HardwareInformation.qwMemorySize`), in bytes.
fn gpu_vram_bytes() -> Option<u64> {
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_BINARY, REG_DWORD, REG_QWORD, RegCloseKey,
        RegOpenKeyExW, RegQueryValueExW,
    };
    let mut best: Option<u64> = None;
    let value_name = wide("HardwareInformation.qwMemorySize");
    for idx in 0..16u32 {
        let subkey = wide(&format!(
            "SYSTEM\\CurrentControlSet\\Control\\Class\\{{4d36e968-e325-11ce-bfc1-08002be10318}}\\{idx:04}"
        ));
        let mut hkey: HKEY = std::ptr::null_mut();
        // SAFETY: NUL-terminated UTF-16 subkey path, read-only handle closed below.
        let opened =
            unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, subkey.as_ptr(), 0, KEY_READ, &mut hkey) };
        if opened != 0 {
            continue;
        }
        let mut kind: u32 = 0;
        let mut buf = [0u8; 8];
        let mut len = buf.len() as u32;
        // SAFETY: valid open registry key and 8-byte output buffer.
        let queried = unsafe {
            RegQueryValueExW(
                hkey,
                value_name.as_ptr(),
                std::ptr::null(),
                &mut kind,
                buf.as_mut_ptr(),
                &mut len,
            )
        };
        // SAFETY: closing the handle opened above.
        unsafe { RegCloseKey(hkey) };
        if queried != 0 {
            continue;
        }
        let bytes = match (kind, len) {
            (REG_QWORD | REG_BINARY, 8) => Some(u64::from_le_bytes(buf)),
            (REG_DWORD | REG_BINARY, 4) => Some(u64::from(u32::from_le_bytes([
                buf[0], buf[1], buf[2], buf[3],
            ]))),
            _ => None,
        };
        if let Some(v) = bytes.filter(|&v| v > 0) {
            best = Some(best.map_or(v, |cur| cur.max(v)));
        }
    }
    best
}

/// Warning shown when 4x or higher DLSS Frame Generation is picked on a card
/// with 8 GB or less of video memory (`mandy a45f8d299`). Unknown VRAM, Off,
/// 2x, and 3x never warn; the choice is not blocked.
fn fg_vram_warning(framegen_value: &str, vram_bytes: Option<u64>) -> Option<String> {
    let vram = vram_bytes?;
    if vram > FG_WARN_MAX_VRAM_BYTES {
        return None;
    }
    let mult: u32 = framegen_value.parse().ok()?;
    if mult >= 4 {
        let gb = (vram + (1 << 29)) >> 30;
        Some(format!(
            "Warning: {mult}x Frame Gen on {gb} GB VRAM may freeze (use 2x/3x or Off)"
        ))
    } else {
        None
    }
}

/// The status line the window opens with: a page-file warning under `COMMIT_WANTED_GB`.
fn ready_text(limit_gb: Option<u64>) -> String {
    match limit_gb {
        Some(gb) if gb < COMMIT_WANTED_GB => {
            format!("Page file low ({gb} GB): raise to {COMMIT_WANTED_GB}+ GB (sysdm.cpl)")
        }
        _ => "Ready.".to_owned(),
    }
}

/// Status line for the current launcher selection: prioritizes the 8 GB 4x+ FG
/// warning, then falls back to `ready_text`.
fn status_for_choice(choice: &Choice, limit_gb: Option<u64>, vram_bytes: Option<u64>) -> String {
    let fg = FRAMEGEN.get(choice.combos[3]).map_or("0", |&(v, _)| v);
    fg_vram_warning(fg, vram_bytes).unwrap_or_else(|| ready_text(limit_gb))
}

fn pick_mod_dll(owner: HWND) -> Option<PathBuf> {
    let mut file = [0u16; 1024];
    let filter: Vec<u16> = "Mod DLL (storymenu.dll)\0*.dll\0All files\0*.*\0\0"
        .encode_utf16()
        .collect();
    // SAFETY: a zeroed OPENFILENAMEW is valid; the buffers outlive the call.
    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = file.as_mut_ptr();
    ofn.nMaxFile = file.len() as u32;
    let title = wide("Pick a Mod DLL (e.g. SunshineMenu storymenu.dll)");
    ofn.lpstrTitle = title.as_ptr();
    ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST;
    // SAFETY: valid pointers into stack buffers.
    let ok = unsafe { GetOpenFileNameW(&mut ofn) } != 0;
    if !ok {
        return None;
    }
    let len = file.iter().position(|&c| c == 0).unwrap_or(file.len());
    Some(PathBuf::from(String::from_utf16_lossy(&file[..len])))
}

fn on_mod_dll(hwnd: HWND) {
    let Some(path) = pick_mod_dll(hwnd) else {
        return;
    };
    let Some(file) = settings_file() else {
        return;
    };
    let current = std::fs::read_to_string(&file).unwrap_or_default();
    let updated = merge(
        &current,
        &[(K_MOD_DLL, path.to_string_lossy().into_owned())],
    );
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = std::fs::write(&file, updated) {
        message(hwnd, &format!("Could not save Mod DLL setting: {e}"));
        return;
    }
    if let Some(ui) = UI.get() {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        set_text(
            ui.status,
            &format!("Mod DLL set: {name}  (in-world: press F5 -> Multiplayer / Mod DLL)"),
        );
    }
}

fn pick_game(owner: HWND) -> Option<PathBuf> {
    let mut file = [0u16; 1024];
    let filter: Vec<u16> = format!("{GAME}\0{GAME}\0All files\0*.*\0\0")
        .encode_utf16()
        .collect();
    // SAFETY: a zeroed OPENFILENAMEW is valid; the buffers outlive the call.
    let ok = unsafe {
        let mut ofn: OPENFILENAMEW = std::mem::zeroed();
        ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        ofn.hwndOwner = owner;
        ofn.lpstrFilter = filter.as_ptr();
        ofn.lpstrFile = file.as_mut_ptr();
        ofn.nMaxFile = file.len() as u32;
        ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
        GetOpenFileNameW(&mut ofn) != 0
    };
    let len = file.iter().position(|c| *c == 0).unwrap_or(file.len());
    ok.then(|| PathBuf::from(String::from_utf16_lossy(&file[..len])))
}

/// Save, then (for Play without a precompile) start the game, else precompile first.
fn on_press(hwnd: HWND, play: bool) {
    let Some(ui) = UI.get() else { return };
    if RUN.with_borrow(|r| r.child.is_some()) {
        return;
    }
    let choice = read_choice(&ui);
    let Some(file) = settings_file() else {
        return message(hwnd, "No %LOCALAPPDATA% to keep the settings in.");
    };
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    let Some((game, picked)) = find_game(hwnd, &text) else {
        return;
    };
    let mut lines = updates(&choice);
    if picked {
        lines.push((K_GAME, game.to_string_lossy().into_owned()));
    }
    let saved = merge(&text, &lines);
    let wrote = file
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&file, &saved));
    if let Err(e) = wrote {
        return message(
            hwnd,
            &format!("The settings were not saved ({}): {e}", file.display()),
        );
    }
    if play && !choice.precompile {
        return start_game(hwnd, &game);
    }
    if let Err(e) = start_precompile(hwnd, &ui, &game, &saved, play) {
        message(hwnd, &format!("The precompile did not start: {e:#}"));
    }
}

/// `Dekubi X.exe play <title>` beside no window, then this one closes. The saved settings
/// are what `play` reads; `DEKUBI_STREAMLINE_DIR` and the rest of the environment go along.
fn start_game(hwnd: HWND, game: &Path) {
    let started = std::env::current_exe().and_then(|me| {
        Command::new(me)
            .arg("play")
            .arg(game)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
    });
    match started {
        // SAFETY: this window.
        Ok(_) => unsafe {
            DestroyWindow(hwnd);
        },
        Err(e) => message(hwnd, &format!("The game did not start: {e}")),
    }
}

/// `preload` over the title's folder as a child process; its lines come back as `WM_LINE`
/// messages, its end as `WM_DONE`.
fn start_precompile(hwnd: HWND, ui: &Ui, game: &Path, saved: &str, play_after: bool) -> Result<()> {
    let folder = game.parent().context("the title has no folder")?;
    let mut command = Command::new(std::env::current_exe()?);
    command
        .arg("preload")
        .arg(folder)
        .env_remove("DEKUBI_LOG_FILE")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    for (k, v) in preload_env(saved) {
        match v {
            Some(v) => command.env(k, v),
            None => command.env_remove(k),
        };
    }
    let mut child = command.spawn()?;
    let stdout = child.stdout.take().context("no output pipe")?;
    let child = Arc::new(Mutex::new(child));
    RUN.with_borrow_mut(|r| {
        *r = Run {
            child: Some(Arc::clone(&child)),
            play_after,
            game: Some(game.to_path_buf()),
        }
    });
    set_busy(ui, true);
    set_text(ui.status, "Precompiling shaders...");
    let target = hwnd as usize;
    std::thread::spawn(move || {
        for chunk in BufReader::new(stdout).split(b'\n').map_while(|l| l.ok()) {
            // A line may hold carriage returns of a progress that rewrites itself.
            let text = String::from_utf8_lossy(&chunk).into_owned();
            if let Some(line) = text.split('\r').map(str::trim).rfind(|l| !l.is_empty()) {
                let boxed = Box::into_raw(Box::new(line.to_owned()));
                // SAFETY: the window procedure takes the box back; a window already gone
                // only leaves it unfreed.
                unsafe { PostMessageW(target as HWND, WM_LINE, 0, boxed as LPARAM) };
            }
        }
        let ok = child
            .lock()
            .ok()
            .and_then(|mut c| c.wait().ok())
            .is_some_and(|s| s.success());
        // SAFETY: a plain message to the window.
        unsafe { PostMessageW(target as HWND, WM_DONE, usize::from(ok), 0) };
    });
    Ok(())
}

/// Stops a precompile in progress, and the processes it started.
fn stop_precompile() {
    let child = RUN.with_borrow_mut(|r| r.child.take());
    if let Some(child) = child
        && let Ok(mut c) = child.lock()
    {
        let _ = Command::new("taskkill")
            .args(["/PID", &c.id().to_string(), "/T", "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        let _ = c.kill();
    }
}

fn on_done(hwnd: HWND, ok: bool) {
    let Some(ui) = UI.get() else { return };
    let (play_after, game) = RUN.with_borrow_mut(|r| {
        r.child = None;
        (r.play_after, r.game.take())
    });
    set_busy(&ui, false);
    // SAFETY: this window's progress bar.
    unsafe { SendMessageW(ui.bar, PBM_SETPOS, if ok { 100 } else { 0 }, 0) };
    if play_after && let Some(game) = game {
        // As `play --preload` does: a stopped preload keeps what it made; the game starts.
        set_text(
            ui.status,
            if ok {
                "Starting the game..."
            } else {
                "The precompile stopped; starting the game..."
            },
        );
        return start_game(hwnd, &game);
    }
    set_text(
        ui.status,
        if ok {
            "Shaders precompiled."
        } else {
            "The precompile stopped; what it made is kept."
        },
    );
}

// ---- The second window: the F1 menu's other settings, chosen before the game starts ----

/// The keys the main window shows (the Series S picture follows DLSS there).
const MAIN_KEYS: [&str; 8] = [
    K_CONSOLE, K_RES, K_DLSS, K_S_RES, K_FRAMEGEN, K_FG_TYPE, K_FPS, K_RAYS,
];
/// The menu's key bindings row: a button here, the file opens in Notepad.
const K_BINDS: &str = "DEKUBI_MENU_KEY_BINDINGS";
/// Short words kept in capitals when the menu's capitals are turned into sentences.
const ACRONYMS: [&str; 17] = [
    "DLSS", "DLAA", "RTX", "FSR", "AMD", "NVIDIA", "CPU", "GPU", "MFG", "FPS", "PC", "BVH", "UAV",
    "GB", "KB", "X", "S",
];

/// The menu's rows that the main window does not show.
fn more_items(all: Vec<ally_gpu::LauncherItem>) -> Vec<ally_gpu::LauncherItem> {
    all.into_iter()
        .filter(|i| i.var != K_BINDS && !MAIN_KEYS.contains(&i.var))
        .collect()
}

/// The menu's capitals as a sentence: acronyms and words with digits stay as they are.
fn sentence(text: &str) -> String {
    let mut out = String::new();
    let mut start = true;
    for word in text.split(' ').filter(|w| !w.is_empty()) {
        let core = word.trim_matches(|c: char| !c.is_alphanumeric());
        let keep = ACRONYMS.contains(&core) || core.chars().any(|c| c.is_ascii_digit());
        let lower = word.to_lowercase();
        let shown = if keep {
            word.to_owned()
        } else if start {
            let mut chars = lower.chars();
            chars
                .next()
                .map(|c| c.to_uppercase().chain(chars).collect())
                .unwrap_or_default()
        } else {
            lower
        };
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&shown);
        start = word.ends_with('.') || word.ends_with(':');
    }
    out
}

/// The entry a row starts on: the saved value, else what `play` sets, else the entry for
/// "unset" (value ""), else the first.
fn start_index(var: &str, values: &[(&str, &str)], saved: Option<&str>) -> usize {
    let wanted = saved
        .or_else(|| crate::play::default_setting(var))
        .unwrap_or("");
    values
        .iter()
        .position(|(v, _)| *v == wanted)
        .or_else(|| values.iter().position(|(v, _)| v.is_empty()))
        .unwrap_or(0)
}

/// The lines to write: only the rows changed since the window opened. A value "" stays as
/// `KEY=` in the file, as the menu saves it (`play` reads it as unset).
fn more_updates(
    items: &[ally_gpu::LauncherItem],
    start: &[usize],
    now: &[usize],
) -> Vec<(&'static str, String)> {
    items
        .iter()
        .enumerate()
        .filter(|(i, _)| start[*i] != now[*i])
        .map(|(i, item)| (item.var, item.values[now[i]].0.to_owned()))
        .collect()
}

const ID_MORE: i32 = 135;
const ID_MORE_SAVE: i32 = 190;
const ID_MORE_CANCEL: i32 = 191;
const ID_MORE_BINDS: i32 = 192;
const ID_MORE_COMBO: i32 = 200; // + the row
const CBN_SELCHANGE: u32 = 1;
const CBN_SETFOCUS: u32 = 3;
const ROW_H: i32 = 32;
const COL_W: i32 = 460;

/// The second window's rows and controls.
struct More {
    hwnd: HWND,
    owner: HWND,
    pane: HWND,
    font: HFONT,
    font_bold: HFONT,
    items: Vec<ally_gpu::LauncherItem>,
    start: Vec<usize>,
    combos: Vec<HWND>,
    about: HWND,
    scroll_y: i32,
    scroll_max: i32,
    pane_h: i32,
}

thread_local! {
    static MORE: RefCell<Option<More>> = const { RefCell::new(None) };
}

fn more_window() -> Option<HWND> {
    MORE.with_borrow(|m| m.as_ref().map(|m| m.hwnd))
}

/// Scrolls the `More` settings child pane to `next_y` (clamped to `[0, scroll_max]`).
fn scroll_more_to(next_y: i32) {
    MORE.with_borrow_mut(|slot| {
        let Some(m) = slot.as_mut() else {
            return;
        };
        let target = next_y.clamp(0, m.scroll_max);
        let delta = m.scroll_y - target;
        if delta == 0 {
            return;
        }
        m.scroll_y = target;
        let si = SCROLLINFO {
            cbSize: size_of::<SCROLLINFO>() as u32,
            fMask: SIF_POS,
            nMin: 0,
            nMax: 0,
            nPage: 0,
            nPos: target,
            nTrackPos: 0,
        };
        // SAFETY: `m.pane` is this thread's child viewport window.
        unsafe {
            SetScrollInfo(m.pane, SB_VERT, &si, 1);
            ScrollWindowEx(
                m.pane,
                0,
                delta,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                SW_SCROLLCHILDREN | SW_INVALIDATE | SW_ERASE,
            );
        }
    });
}

/// Opens the second window over `owner`, which waits (disabled) until it closes.
fn on_more(owner: HWND) {
    if more_window().is_some() {
        return;
    }
    let items = more_items(ally_gpu::launcher_items());
    let text = settings_file()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .unwrap_or_default();
    let start: Vec<usize> = items
        .iter()
        .map(|i| start_index(i.var, i.values, read_value(&text, i.var).as_deref()))
        .collect();
    let rows = items.len().div_ceil(2) as i32;
    let content_h = 16 + rows * ROW_H + 12;
    // SAFETY: plain Win32 window set-up on this thread; strings are NUL-terminated and
    // outlive each call, and the window procedures are `more_proc` / `more_pane_proc` below.
    unsafe {
        let wa = work_area();
        let max_client_h = (wa.bottom - wa.top - 100).clamp(360, 680);
        let footer_h = 16 + 56 + 14 + 36 + 18;
        let pane_h = content_h.min(max_client_h - footer_h).max(200);
        let needs_scroll = content_h > pane_h;
        let scroll_w = if needs_scroll { 22 } else { 0 };
        let pane_w = 20 + 2 * COL_W + scroll_w;
        let width = pane_w + 20;
        let height = 16 + pane_h + footer_h;

        let instance = GetModuleHandleW(std::ptr::null());
        let class = wide("DekubiXMore");
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(more_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: LoadIconW(instance, std::ptr::without_provenance(1)),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: BRUSH.get(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class.as_ptr(),
        };
        RegisterClassW(&wc);

        let pane_class = wide("DekubiXMorePane");
        let pwc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(more_pane_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: std::ptr::null_mut(),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: SURFACE_BRUSH.get(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: pane_class.as_ptr(),
        };
        RegisterClassW(&pwc);

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
        let mut frame = RECT {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        };
        AdjustWindowRect(&mut frame, style, 0);
        let (win_w, win_h) = (frame.right - frame.left, frame.bottom - frame.top);
        let (win_x, win_y) = centered_pos(win_w, win_h);
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            wide("Dekubi X — More Settings").as_ptr(),
            style,
            win_x,
            win_y,
            win_w,
            win_h,
            owner,
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return message(owner, "The settings window did not open.");
        }
        apply_dark_frame(hwnd);

        let font = make_font(-14, 400);
        let font_bold = make_font(-14, 600);
        let dark_cfd = wide("DarkMode_CFD");
        let dark_exp = wide("DarkMode_Explorer");

        let pane = CreateWindowExW(
            0,
            pane_class.as_ptr(),
            wide("").as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | if needs_scroll { WS_VSCROLL } else { 0 },
            10,
            16,
            pane_w,
            pane_h,
            hwnd,
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        if needs_scroll {
            SetWindowTheme(pane, dark_exp.as_ptr(), std::ptr::null());
            let si = SCROLLINFO {
                cbSize: size_of::<SCROLLINFO>() as u32,
                fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
                nMin: 0,
                nMax: content_h - 1,
                nPage: pane_h as u32,
                nPos: 0,
                nTrackPos: 0,
            };
            SetScrollInfo(pane, SB_VERT, &si, 1);
        }

        let make_in = |parent: HWND,
                       class: &str,
                       text: &str,
                       style: u32,
                       id: i32,
                       x: i32,
                       y: i32,
                       w: i32,
                       h: i32| {
            let c = CreateWindowExW(
                0,
                wide(class).as_ptr(),
                wide(text).as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | style,
                x,
                y,
                w,
                h,
                parent,
                id as usize as *mut _,
                instance,
                std::ptr::null(),
            );
            SendMessageW(c, WM_SETFONT, font as WPARAM, 1);
            c
        };
        let mut combos = Vec::new();
        for (i, item) in items.iter().enumerate() {
            let (col, row) = (i as i32 / rows, i as i32 % rows);
            let (x, y) = (16 + COL_W * col, 14 + ROW_H * row);
            make_in(
                pane,
                "STATIC",
                &sentence(item.label),
                SS_LEFT,
                0,
                x,
                y + 4,
                228,
                22,
            );
            let c = make_in(
                pane,
                "COMBOBOX",
                "",
                CBS_DROPDOWNLIST as u32 | WS_VSCROLL | WS_TABSTOP,
                ID_MORE_COMBO + i as i32,
                x + 232,
                y,
                206,
                260,
            );
            SetWindowTheme(c, dark_cfd.as_ptr(), std::ptr::null());
            for (_, shown) in item.values {
                SendMessageW(
                    c,
                    CB_ADDSTRING,
                    0,
                    wide(&sentence(shown)).as_ptr() as LPARAM,
                );
            }
            SendMessageW(c, CB_SETCURSEL, start[i], 0);
            combos.push(c);
        }
        let below = 16 + pane_h + 14;
        let about = make_in(
            hwnd,
            "STATIC",
            "Pick a setting to see what it does. Changes apply at the next start.",
            SS_LEFT,
            0,
            20,
            below,
            width - 40,
            56,
        );
        let y = below + 56 + 12;
        make_in(
            hwnd,
            "BUTTON",
            "Key bindings (Notepad)...",
            BS_OWNERDRAW as u32 | WS_TABSTOP,
            ID_MORE_BINDS,
            20,
            y,
            210,
            34,
        );
        make_in(
            hwnd,
            "BUTTON",
            "Save",
            BS_OWNERDRAW as u32 | WS_TABSTOP,
            ID_MORE_SAVE,
            width - 240,
            y,
            105,
            34,
        );
        make_in(
            hwnd,
            "BUTTON",
            "Cancel",
            BS_OWNERDRAW as u32 | WS_TABSTOP,
            ID_MORE_CANCEL,
            width - 125,
            y,
            105,
            34,
        );
        MORE.set(Some(More {
            hwnd,
            owner,
            pane,
            font,
            font_bold,
            items,
            start,
            combos,
            about,
            scroll_y: 0,
            scroll_max: (content_h - pane_h).max(0),
            pane_h,
        }));
        EnableWindow(owner, 0);
        ShowWindow(hwnd, SW_SHOW);
    }
}

/// Enables the main window again and closes the second one.
fn close_more() {
    let Some((hwnd, owner)) = MORE.with_borrow(|m| m.as_ref().map(|m| (m.hwnd, m.owner))) else {
        return;
    };
    // SAFETY: this thread's two windows; the owner is enabled first so it keeps the focus.
    unsafe {
        EnableWindow(owner, 1);
        DestroyWindow(hwnd);
    }
}

/// Writes the changed rows into the settings file (the lines it does not own are kept).
fn on_more_save() {
    let Some((hwnd, updates)) = MORE.with_borrow(|m| {
        let m = m.as_ref()?;
        let now: Vec<usize> = m
            .combos
            .iter()
            .zip(&m.start)
            .map(|(c, s)| {
                // SAFETY: a message to this window's own control.
                let n = unsafe { SendMessageW(*c, CB_GETCURSEL, 0, 0) };
                usize::try_from(n).unwrap_or(*s)
            })
            .collect();
        Some((m.hwnd, more_updates(&m.items, &m.start, &now)))
    }) else {
        return;
    };
    if !updates.is_empty() {
        let Some(file) = settings_file() else {
            return message(hwnd, "No %LOCALAPPDATA% to keep the settings in.");
        };
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let wrote = file
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&file, merge(&text, &updates)));
        if let Err(e) = wrote {
            return message(
                hwnd,
                &format!("The settings were not saved ({}): {e}", file.display()),
            );
        }
    }
    close_more();
}

/// Opens `bindings.ini` (beside the settings; the defaults are written if it is not there).
fn on_bindings(owner: HWND) {
    let Some(file) = settings_file().map(|f| f.with_file_name("bindings.ini")) else {
        return message(owner, "No %LOCALAPPDATA% to keep the settings in.");
    };
    let opened = file
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| crate::play::default_bindings(&file))
        .and_then(|()| Command::new("notepad.exe").arg(&file).spawn().map(drop));
    if let Err(e) = opened {
        message(owner, &format!("The bindings file did not open: {e}"));
    }
}

/// The help of a row, in the status area at the bottom.
fn show_about(row: usize) {
    MORE.with_borrow(|m| {
        if let Some(m) = m
            && let Some(item) = m.items.get(row)
        {
            let help = sentence(&item.about.join(" "));
            let text = if help.is_empty() {
                sentence(item.label)
            } else {
                format!("{}: {help}", sentence(item.label))
            };
            set_text(m.about, &text);
        }
    });
}

unsafe extern "system" fn more_pane_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let (id, code) = ((wp & 0xffff) as i32, (wp >> 16) as u32);
            if id >= ID_MORE_COMBO && (code == CBN_SELCHANGE || code == CBN_SETFOCUS) {
                show_about((id - ID_MORE_COMBO) as usize);
            }
            0
        }
        WM_VSCROLL => {
            let (cur, page) = MORE.with_borrow(|m| {
                m.as_ref()
                    .map_or((0, 200), |m| (m.scroll_y, (m.pane_h - ROW_H).max(ROW_H)))
            });
            let code = (wp & 0xffff) as i32;
            let next = match code {
                SB_LINEUP => cur - ROW_H,
                SB_LINEDOWN => cur + ROW_H,
                SB_PAGEUP => cur - page,
                SB_PAGEDOWN => cur + page,
                SB_THUMBTRACK | SB_THUMBPOSITION => {
                    let mut si = SCROLLINFO {
                        cbSize: size_of::<SCROLLINFO>() as u32,
                        fMask: SIF_TRACKPOS,
                        nMin: 0,
                        nMax: 0,
                        nPage: 0,
                        nPos: 0,
                        nTrackPos: 0,
                    };
                    // SAFETY: `hwnd` is this pane's window handle.
                    unsafe { GetScrollInfo(hwnd, SB_VERT, &mut si) };
                    si.nTrackPos
                }
                _ => cur,
            };
            scroll_more_to(next);
            0
        }
        WM_MOUSEWHEEL => {
            let wheel = ((wp >> 16) as u16) as i16;
            let cur = MORE.with_borrow(|m| m.as_ref().map_or(0, |m| m.scroll_y));
            let steps = i32::from(wheel) / 120;
            scroll_more_to(cur - steps * ROW_H * 2);
            0
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            // SAFETY: `wp` is the control's device context.
            unsafe {
                SetTextColor(wp as HDC, FG);
                SetBkColor(wp as HDC, SURFACE);
            }
            SURFACE_BRUSH.get() as LRESULT
        }
        // SAFETY: the default handling of the same message.
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

unsafe extern "system" fn more_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let (id, code) = ((wp & 0xffff) as i32, (wp >> 16) as u32);
            match id {
                ID_MORE_SAVE if code == BN_CLICKED => on_more_save(),
                ID_MORE_CANCEL if code == BN_CLICKED => close_more(),
                ID_MORE_BINDS if code == BN_CLICKED => on_bindings(hwnd),
                i if i >= ID_MORE_COMBO && (code == CBN_SELCHANGE || code == CBN_SETFOCUS) => {
                    show_about((i - ID_MORE_COMBO) as usize)
                }
                _ => {}
            }
            0
        }
        WM_MOUSEWHEEL => {
            let wheel = ((wp >> 16) as u16) as i16;
            let cur = MORE.with_borrow(|m| m.as_ref().map_or(0, |m| m.scroll_y));
            let steps = i32::from(wheel) / 120;
            scroll_more_to(cur - steps * ROW_H * 2);
            0
        }
        WM_DRAWITEM => {
            // SAFETY: `lp` points to a valid `DRAWITEMSTRUCT` during `WM_DRAWITEM`.
            let dis = unsafe { &*(lp as *const DRAWITEMSTRUCT) };
            let primary = dis.CtlID as i32 == ID_MORE_SAVE;
            let font = MORE.with_borrow(|m| {
                m.as_ref().map_or(std::ptr::null_mut(), |m| {
                    if primary { m.font_bold } else { m.font }
                })
            });
            // SAFETY: `dis` is valid for this message.
            unsafe { draw_button(dis, primary, font) };
            1
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let is_about = MORE.with_borrow(|m| m.as_ref().is_some_and(|m| lp as HWND == m.about));
            // SAFETY: `wp` is the control's device context.
            unsafe {
                SetTextColor(wp as HDC, if is_about { EMERALD } else { FG });
                SetBkColor(wp as HDC, BG);
            }
            BRUSH.get() as LRESULT
        }
        WM_CLOSE => {
            close_more();
            0
        }
        WM_DESTROY => {
            if let Some(m) = MORE.take() {
                // SAFETY: the fonts this window made, no longer used.
                unsafe {
                    DeleteObject(m.font);
                    DeleteObject(m.font_bold);
                }
            }
            0
        }
        // SAFETY: the default handling of the same message.
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            // SAFETY: `hwnd` is the main launcher window.
            unsafe { paint_main(hwnd) };
            0
        }
        WM_DRAWITEM => {
            // SAFETY: `lp` points to a valid `DRAWITEMSTRUCT` during `WM_DRAWITEM`.
            let dis = unsafe { &*(lp as *const DRAWITEMSTRUCT) };
            let primary = dis.CtlID as i32 == ID_PLAY;
            let font = UI.get().map_or(std::ptr::null_mut(), |ui| {
                if primary { ui.font_bold } else { ui.font_body }
            });
            // SAFETY: `dis` is valid for this message.
            unsafe { draw_button(dis, primary, font) };
            1
        }
        WM_COMMAND if (wp >> 16) as u32 == CBN_SELCHANGE => {
            if (wp & 0xffff) as i32 == ID_COMBO + 3
                && RUN.with_borrow(|r| r.child.is_none())
                && let Some(ui) = UI.get()
            {
                let choice = read_choice(&ui);
                set_text(
                    ui.status,
                    &status_for_choice(&choice, commit_limit_gb(), gpu_vram_bytes()),
                );
            }
            0
        }
        WM_COMMAND if (wp >> 16) as u32 == BN_CLICKED => {
            match (wp & 0xffff) as i32 {
                ID_PLAY => on_press(hwnd, true),
                ID_PRECOMPILE => on_press(hwnd, false),
                ID_LOCATE => on_locate(hwnd),
                ID_MOD_DLL => on_mod_dll(hwnd),
                ID_PAGEFILE => {
                    let _ = Command::new("control.exe")
                        .args(["sysdm.cpl,,3"])
                        .creation_flags(CREATE_NO_WINDOW)
                        .spawn();
                }
                ID_MORE => on_more(hwnd),
                ID_QUIT => {
                    stop_precompile();
                    // SAFETY: this window.
                    unsafe { DestroyWindow(hwnd) };
                }
                _ => {}
            }
            0
        }
        WM_UPDATE => {
            // SAFETY: the box the update check made for this message.
            let (tag, page) = *unsafe { Box::from_raw(lp as *mut (String, String)) };
            set_text(
                hwnd,
                &format!("Dekubi X {} - update {tag} available", env!("CARGO_PKG_VERSION")),
            );
            // Asked once a release: the settings file remembers the last one shown.
            let file = settings_file();
            let text = file
                .as_ref()
                .and_then(|f| std::fs::read_to_string(f).ok())
                .unwrap_or_default();
            if read_value(&text, "update_seen").as_deref() != Some(tag.as_str()) {
                let body = wide(&format!(
                    "Dekubi X {tag} is out (you have {}).

Open its release page?",
                    env!("CARGO_PKG_VERSION")
                ));
                let caption = wide("Dekubi X update");
                // SAFETY: NUL-terminated strings that outlive the call.
                let answer = unsafe {
                    MessageBoxW(hwnd, body.as_ptr(), caption.as_ptr(), MB_YESNO | MB_ICONINFORMATION)
                };
                if answer == IDYES {
                    let _ = std::process::Command::new("explorer.exe").arg(&page).spawn();
                }
                if let Some(file) = file {
                    let _ = std::fs::create_dir_all(file.parent().unwrap_or(Path::new(".")));
                    let _ = std::fs::write(&file, merge(&text, &[("update_seen", tag)]));
                }
            }
            0
        }
        WM_LINE => {
            // SAFETY: the box `start_precompile`'s reader made for this message.
            let line = unsafe { Box::from_raw(lp as *mut String) };
            if let Some(ui) = UI.get() {
                set_text(ui.status, &line);
                if let Some(percent) = parse_progress(&line) {
                    // SAFETY: this window's progress bar.
                    unsafe { SendMessageW(ui.bar, PBM_SETPOS, percent as usize, 0) };
                }
            }
            0
        }
        WM_DONE => {
            on_done(hwnd, wp == 1);
            0
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let is_status = UI.get().is_some_and(|ui| lp as HWND == ui.status);
            let is_last_run = UI.get().is_some_and(|ui| lp as HWND == ui.last_run);
            let (fg, bg, brush) = if is_status {
                (EMERALD, BG, BRUSH.get())
            } else if is_last_run {
                (MUTED, SURFACE, SURFACE_BRUSH.get())
            } else {
                (FG, SURFACE, SURFACE_BRUSH.get())
            };
            // SAFETY: `wp` is the control's device context.
            unsafe {
                SetTextColor(wp as HDC, fg);
                SetBkColor(wp as HDC, bg);
            }
            brush as LRESULT
        }
        WM_CLOSE => {
            stop_precompile();
            // SAFETY: this window.
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_DESTROY => {
            if let Some(ui) = UI.take() {
                // SAFETY: the fonts this window made, no longer used.
                unsafe {
                    DeleteObject(ui.font_title);
                    DeleteObject(ui.font_sub);
                    DeleteObject(ui.font_body);
                    DeleteObject(ui.font_bold);
                }
            }
            // SAFETY: ends this thread's message loop.
            unsafe { PostQuitMessage(0) };
            0
        }
        // SAFETY: the default handling of the same message.
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_last_value_and_the_menus_spellings() {
        let text = "# saved by the F1 menu\r\nDEKUBI_MENU_DLSS=quality\r\nDEKUBI_MENU_DLSS=performance\r\n\
                    DEKUBI_MENU_FRAMEGEN=3\r\nDEKUBI_MENU_FPS=60\r\nDEKUBI_BVH_BUILDER=1\r\n";
        let c = load(text);
        assert_eq!(DLSS[c.combos[2]].0, "performance");
        assert_eq!(FRAMEGEN[c.combos[3]].0, "3");
        assert_eq!(FG_TYPES[c.combos[4]].0, "auto");
        assert_eq!(FPS[c.combos[5]].0, "60");
        assert!(c.rays && c.precompile);
        // Nothing saved: play's defaults.
        let d = load("");
        assert_eq!(
            (DLSS[d.combos[2]].0, FPS[d.combos[5]].0),
            ("quality", "1000")
        );
        assert!(!d.rays && d.precompile);
    }

    #[test]
    fn merge_keeps_foreign_lines_and_replaces_ours_once() {
        let text = "# note\r\nDEKUBI_MENU_FPS=30\r\nDEKUBI_AMBIENT=0.8\r\nDEKUBI_MENU_FPS=60\r\nDEKUBI_BVH_BUILDER=1\r\n";
        let out = merge(
            text,
            &[
                ("DEKUBI_MENU_FPS", "120".into()),
                ("DEKUBI_BVH_BUILDER", String::new()),
                ("DEKUBI_LAUNCHER_PRECOMPILE", "0".into()),
            ],
        );
        assert_eq!(
            out,
            "# note\r\nDEKUBI_MENU_FPS=120\r\nDEKUBI_AMBIENT=0.8\r\nDEKUBI_BVH_BUILDER=\r\nDEKUBI_LAUNCHER_PRECOMPILE=0\r\n"
        );
        // What the window writes, it reads back.
        let mut c = load("");
        c.combos = [1, 2, 4, 2, 4, 1, 1];
        c.rays = true;
        c.precompile = false;
        assert_eq!(load(&merge(&out, &updates(&c))), c);
        assert_eq!(
            read_value(&merge("", &updates(&c)), K_S_RES).as_deref(),
            Some("540")
        );
    }

    #[test]
    fn more_rows_skip_the_main_window_and_start_where_saved() {
        let rows = more_items(ally_gpu::launcher_items());
        assert!(
            rows.iter()
                .all(|r| !MAIN_KEYS.contains(&r.var) && r.var != K_BINDS)
        );
        assert!(rows.iter().any(|r| r.var == "DEKUBI_ADVISOR"));
        let a = rows.iter().find(|r| r.var == "DEKUBI_AMBIENT").unwrap();
        let at = |saved| a.values[start_index(a.var, a.values, saved)].0;
        // Saved, then unset by "", then a value the list does not have.
        assert_eq!(at(Some("0.5")), "0.5");
        assert_eq!(at(Some("")), "");
        assert_eq!(at(Some("9")), "");
        // No "" entry: the first.
        let f = rows.iter().find(|r| r.var == "DEKUBI_FPS_LINE").unwrap();
        assert_eq!(start_index(f.var, f.values, Some("7")), 0);
    }

    #[test]
    fn more_writes_only_changed_rows_and_empty_values_stay_as_keys() {
        let rows = more_items(ally_gpu::launcher_items());
        let start = vec![0; rows.len()];
        let mut now = start.clone();
        assert!(more_updates(&rows, &start, &now).is_empty());
        let i = rows.iter().position(|r| r.var == "DEKUBI_AMBIENT").unwrap();
        now[i] = rows[i]
            .values
            .iter()
            .position(|(v, _)| v.is_empty())
            .unwrap();
        let ups = more_updates(&rows, &start, &now);
        assert_eq!(ups, [("DEKUBI_AMBIENT", String::new())]);
        let text = merge("# n\r\nDEKUBI_AMBIENT=0.8\r\nDEKUBI_X=1\r\n", &ups);
        assert_eq!(text, "# n\r\nDEKUBI_AMBIENT=\r\nDEKUBI_X=1\r\n");
    }

    #[test]
    fn menu_capitals_become_sentences() {
        assert_eq!(sentence("DLSS MODEL"), "DLSS model");
        assert_eq!(
            sentence("FRAME GEN PAUSED IN MOVIES"),
            "Frame gen paused in movies"
        );
        assert_eq!(sentence("ON. THE CARD (RTX 40)."), "On. The card (RTX 40).");
    }

    #[test]
    fn the_game_is_found_in_a_sub_folder() {
        let root = std::env::temp_dir().join(format!("dekubi-scan-{}", std::process::id()));
        let deep = root.join("a").join("b");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join(GAME), b"").unwrap();
        assert_eq!(scan_for_game(&root, 4), Some(deep.join(GAME)));
        assert_eq!(scan_for_game(&root, 0), None, "two levels down, not zero");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_low_page_file_is_said() {
        assert!(ready_text(Some(59)).contains("Page file low (59 GB)"));
        assert_eq!(ready_text(Some(96)), "Ready.");
        assert_eq!(ready_text(None), "Ready.");
    }

    #[test]
    fn fg_vram_warning_flags_4x_and_up_on_8gb_or_less() {
        const GIB: u64 = 1 << 30;
        assert!(fg_vram_warning("4", Some(8 * GIB)).is_some());
        assert!(fg_vram_warning("5", Some(8 * GIB)).is_some());
        assert!(fg_vram_warning("6", Some(6 * GIB)).is_some());
        assert!(fg_vram_warning("3", Some(8 * GIB)).is_none());
        assert!(fg_vram_warning("2", Some(8 * GIB)).is_none());
        assert!(fg_vram_warning("0", Some(8 * GIB)).is_none());
        assert!(fg_vram_warning("4", Some(12 * GIB)).is_none());
        assert!(fg_vram_warning("4", None).is_none());
    }

    #[test]
    fn progress_lines() {
        let line = "24000 shaders in the cache, file 27 of 34 (79 %, 84 % of bytes), 2 s";
        assert_eq!(parse_progress(line), Some(79));
        assert_eq!(parse_progress("24000 of 30000, 12 s"), Some(80));
        assert_eq!(parse_progress("250 of 1000 in the library, 3 s"), Some(25));
        assert_eq!(parse_progress("2263 to make, 8 processes"), None);
    }

    #[test]
    fn last_run_summary_counts_focused_play_windows() {
        let log = "\
00:37:01.000 INFO  [gpu] 22.0 fps | 45.4ms | focused=true | draws=2000\n\
00:37:02.000 INFO  [gpu] 20.0 fps | 50.0ms | focused=true | draws=2100\n\
00:37:03.000 INFO  [gpu] 14.0 fps | 71.4ms | focused=true | draws=1900\n\
00:37:04.000 INFO  [gpu] 60.0 fps | 16.7ms | focused=true | draws=15\n\
00:37:05.000 INFO  [gpu] 5.0 fps | 200.0ms | focused=false | draws=2000\n";
        let s = summarize_play_log(log).unwrap();
        assert!(s.contains("20.0 fps median"), "{s}");
        assert!(s.contains("14.0 p10"), "{s}");
        assert!(s.contains("33% under 15 fps"), "{s}");
    }
}
