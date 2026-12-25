// Ported from Dekubi-Ally-X (github.com/Dekubi/Dekubi-Ally-X, GPL-3.0-or-later), based on
// larp/larpcity (GPL-3.0-or-later).
//! The launcher window: what a double click on `Dekubi X.exe` shows (`larp launcher` shows it
//! from a terminal).
//!
//! It edits `dekubi-settings.txt` (`play::settings_file`; the choices are turned into the
//! title's `LARP_*` environment by `play::launch_env`); lines it does not own are kept. Play
//! saves, precompiles if asked (the title run once with `LARP_PRELOAD=1`, its output shown as
//! progress), then starts `larp run <title> --execute` and closes. The F10 menu in the game
//! keeps its own settings; a `LARP_*` variable the launcher sets wins over it, as any does.

use std::cell::{Cell, RefCell};
use std::io::{BufRead, BufReader};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

use anyhow::Result;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CLEARTYPE_QUALITY, CreateFontW, CreateSolidBrush, DEFAULT_CHARSET, DT_CENTER,
    DT_END_ELLIPSIS, DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW, EndPaint, FillRect,
    FrameRect, HBRUSH, HDC, HFONT, InvalidateRect, PAINTSTRUCT, SelectObject, SetBkColor,
    SetBkMode, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::System::Console::{FreeConsole, GetConsoleProcessList};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows_sys::Win32::UI::Controls::{
    DRAWITEMSTRUCT, ICC_PROGRESS_CLASS, INITCOMMONCONTROLSEX, InitCommonControlsEx, ODS_DISABLED,
    ODS_FOCUS, ODS_SELECTED, PBM_SETBARCOLOR, PBM_SETBKCOLOR, PBM_SETPOS, PROGRESS_CLASS,
    SetWindowTheme,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRect, BM_GETCHECK, BM_SETCHECK, BN_CLICKED, BS_AUTOCHECKBOX, BS_OWNERDRAW,
    CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL, CBS_DROPDOWNLIST, CreateWindowExW, DefWindowProcW,
    DestroyWindow, DispatchMessageW, GetMessageW, GetWindowTextW, ICON_BIG, ICON_SMALL, IDC_ARROW,
    IDYES, IsDialogMessageW, KillTimer, LoadCursorW, LoadIconW, MB_ICONERROR, MB_ICONINFORMATION,
    MB_OK, MB_YESNO, MSG, MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassW,
    SPI_GETWORKAREA, SW_HIDE, SW_SHOW, SendMessageW, SetTimer, SetWindowTextW, ShowWindow,
    SystemParametersInfoW, TranslateMessage, WM_APP, WM_CLOSE, WM_COMMAND, WM_CTLCOLORBTN,
    WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DRAWITEM, WM_PAINT,
    WM_SETFONT, WM_SETICON, WM_TIMER, WNDCLASSW, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN,
    WS_CLIPSIBLINGS, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

const GAME: &str = "game_scarlett_master.exe";
const SS_LEFT: u32 = 0;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

use super::play::{
    self, Choice, DEFAULTS, FRAMEGEN, K_GAME, K_MOD_DLL, LABELS, TABLES, load, merge, read_value,
    settings_file, updates,
};
use super::{as_dekubi, update};

/// Summarizes the layer's fps lines in a play log (`<fps> fps, <ms> ms/frame (...), <n> draws/frame;`).
fn summarize_play_log(log: &str) -> Option<String> {
    const MIN_PLAY_DRAWS: f64 = 100.0;
    const DIP_FPS: f64 = 15.0;
    let mut fps: Vec<f64> = log
        .lines()
        .filter_map(|line| {
            let (head, rest) = line.split_once(" fps, ")?;
            let draws: f64 = rest
                .split_once(" draws/frame")?
                .0
                .rsplit(|c: char| !c.is_ascii_digit() && c != '.')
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

/// Where a start writes its log: `logs` in Dekubi X's home folder.
fn log_dir() -> Option<PathBuf> {
    settings_file().and_then(|f| f.parent().map(|h| h.join("logs")))
}

/// Reads the newest play log beside the exe (or in `%LOCALAPPDATA%\DekubiX\logs`) for the Last Run card.
fn last_run_line() -> String {
    let mut dirs = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        dirs.push(dir.join("logs"));
    }
    if let Some(home) = log_dir() {
        dirs.push(home);
    }
    let newest = dirs
        .into_iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flatten()
        .filter_map(Result::ok)
        .filter(|e| {
            let name = e.file_name();
            let s = name.to_string_lossy();
            s.starts_with("dekubi-x-play-") && s.ends_with(".log")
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
    if let Some((done,total)) = line.strip_prefix("PROGRESS ").and_then(|s|s.split_once('/')) {
        return done.parse::<u64>().ok()?.saturating_mul(100).checked_div(total.parse().ok()?).map(|p|p.min(100) as u32);
    }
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

const MAIN_W: i32 = 760;
const MAIN_H: i32 = 516;
/// The sidebar of pages (after DropItLikeItsHot's launcher); the page shown sits right of it.
const SIDE_W: i32 = 190;
const CONTENT_X: i32 = SIDE_W + 20;
const PAGES: [&str; 6] = ["Game", "Display", "Upscaling", "HDR", "Mods", "Controls"];
/// The page each combo (`LABELS` order) and each check box (`build_controls` order) is on.
const COMBO_PAGE: [usize; 8] = [0, 1, 2, 2, 2, 3, 1, 2];
const CHECK_PAGE: [usize; 10] = [0, 4, 1, 0, 0, 1, 2, 1, 1, 1];
const CARD1_RECT: RECT = RECT {
    left: CONTENT_X,
    top: 76,
    right: MAIN_W - 20,
    bottom: 330,
};
const CARD3_RECT: RECT = RECT {
    left: CONTENT_X,
    top: 342,
    right: MAIN_W - 20,
    bottom: 382,
};
const CONTROLS_TEXT: &str = "Keyboard and mouse: the Classic PC layout.\r\n\
W A S D move  ·  Shift run  ·  Space jump  ·  Ctrl crouch\r\n\
E / F interact, enter and exit  ·  V melee  ·  X holster\r\n\
Tab weapon wheel  ·  Q cover  ·  C look behind  ·  T focus\r\n\
Y phone  ·  G objective  ·  M map  ·  . or / radio\r\n\
In a vehicle: H horn  ·  L headlights  ·  Q refuel at a pump\r\n\r\n\
Change keys in the game: F10 > Controls (saved to controls.ini).";
const MODS_TEXT: &str = "Mod DLL: a mod menu loaded with the game (for example SunshineMenu).\r\n\
Cheats and Dekubi Online: F5 in the game.";

const ID_COMBO: i32 = 101; // + 0..6
const ID_CHECK: i32 = 111; // + 0..8
const ID_PLAY: i32 = 131;
const ID_PRECOMPILE: i32 = 132;
const ID_QUIT: i32 = 133;
const ID_LOCATE: i32 = 134;
const ID_PAGEFILE: i32 = 136;
const ID_MOD_DLL: i32 = 137;
const ID_UPDATE: i32 = 138;
const ID_PAGE: i32 = 140; // + 0..5
const TIMER_UPDATE: usize = 1;
/// Seconds between finding a newer release and installing it (Cancel update stops it).
const UPDATE_COUNTDOWN_S: u32 = 10;
const CBN_SELCHANGE: u32 = 1;

/// The controls, kept for the window procedure (the one thread that has a window).
#[derive(Clone, Copy)]
struct Ui {
    combos: [HWND; 8],
    checks: [HWND; 10],
    last_run: HWND,
    status: HWND,
    bar: HWND,
    buttons: [HWND; 4],
    /// "Update now", hidden until the update check finds a newer release.
    update: HWND,
    /// The sidebar's page entries (`PAGES` order).
    pages: [HWND; 6],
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
    /// The newer release's tag "Update now" installs.
    static UPDATE_TAG: RefCell<Option<String>> = const { RefCell::new(None) };
    /// The page shown (an index into `PAGES`) and the controls that belong to one page.
    static PAGE: Cell<usize> = const { Cell::new(0) };
    /// Seconds left before the automatic update; 0 when none is pending.
    static COUNTDOWN: Cell<u32> = const { Cell::new(0) };
    static PAGED: RefCell<Vec<(HWND, usize)>> = const { RefCell::new(Vec::new()) };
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
            top: 24,
            right: 24,
            bottom: 50,
        };
        FillRect(hdc, &stripe, accent);
        DeleteObject(accent);

        // Header divider line, and the sidebar's edge.
        let border_br = CreateSolidBrush(BORDER);
        let rule = RECT {
            left: CONTENT_X,
            top: 64,
            right: MAIN_W - 20,
            bottom: 65,
        };
        FillRect(hdc, &rule, border_br);
        let edge = RECT {
            left: SIDE_W,
            top: 0,
            right: SIDE_W + 1,
            bottom: MAIN_H,
        };
        FillRect(hdc, &edge, border_br);

        // Card surfaces.
        let surf = SURFACE_BRUSH.get();
        for card in [CARD1_RECT, CARD3_RECT] {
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
                top: 24,
                right: SIDE_W - 10,
                bottom: 50,
            };
            DrawTextW(hdc, title.as_ptr(), -1, &mut trc, DT_SINGLELINE);
            let page = wide(PAGES[PAGE.get()]);
            let mut prc = RECT {
                left: CONTENT_X,
                top: 13,
                right: MAIN_W - 20,
                bottom: 39,
            };
            DrawTextW(hdc, page.as_ptr(), -1, &mut prc, DT_SINGLELINE);

            SelectObject(hdc, ui.font_sub);
            SetTextColor(hdc, MUTED);
            let sub = wide(&format!(
                "v{}   •   Xbox Series X|S on Windows   •   F10 Settings",
                env!("CARGO_PKG_VERSION")
            ));
            let mut src = RECT {
                left: CONTENT_X,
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

/// What a sidebar entry shows under its name: the page's main setting now.
fn page_value(ui: &Ui, page: usize) -> String {
    // SAFETY: messages to this window's own controls.
    let combo = |i: usize| {
        let n = unsafe { SendMessageW(ui.combos[i], CB_GETCURSEL, 0, 0) };
        usize::try_from(n)
            .ok()
            .and_then(|n| TABLES[i].get(n))
            .map_or(String::new(), |t| t.1.to_owned())
    };
    match page {
        0 => combo(0),
        1 => combo(1),
        2 => combo(2),
        3 => combo(5),
        4 => {
            let on = unsafe { SendMessageW(ui.checks[1], BM_GETCHECK, 0, 0) } != 0;
            if on { "Mods on" } else { "Mods off" }.to_owned()
        }
        _ => "Classic PC".to_owned(),
    }
}

/// A sidebar entry: the page's name and its value; the page shown sits on the card surface with an
/// emerald stripe.
unsafe fn draw_page(dis: &DRAWITEMSTRUCT, page: usize, ui: &Ui) {
    let lit = PAGE.get() == page;
    let rc = dis.rcItem;
    unsafe {
        FillRect(
            dis.hDC,
            &rc,
            if lit {
                SURFACE_BRUSH.get()
            } else {
                BRUSH.get()
            },
        );
        if lit {
            let accent = CreateSolidBrush(EMERALD);
            let stripe = RECT {
                left: rc.left,
                top: rc.top + 8,
                right: rc.left + 3,
                bottom: rc.bottom - 8,
            };
            FillRect(dis.hDC, &stripe, accent);
            DeleteObject(accent);
        }
        SetBkMode(dis.hDC, TRANSPARENT as i32);
        let old = SelectObject(dis.hDC, ui.font_bold);
        SetTextColor(dis.hDC, if lit { FG } else { MUTED });
        let name = wide(PAGES[page]);
        let mut nrc = RECT {
            left: rc.left + 16,
            top: rc.top + 5,
            right: rc.right - 8,
            bottom: rc.top + 25,
        };
        DrawTextW(dis.hDC, name.as_ptr(), -1, &mut nrc, DT_SINGLELINE);
        SelectObject(dis.hDC, ui.font_sub);
        SetTextColor(dis.hDC, if lit { EMERALD } else { MUTED });
        let value = wide(&page_value(ui, page));
        let mut vrc = RECT {
            left: rc.left + 16,
            top: rc.top + 25,
            right: rc.right - 8,
            bottom: rc.bottom - 3,
        };
        DrawTextW(
            dis.hDC,
            value.as_ptr(),
            -1,
            &mut vrc,
            DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        SelectObject(dis.hDC, old);
    }
}

/// Shows page `page`'s controls only, and repaints the header and the sidebar.
fn show_page(parent: HWND, page: usize) {
    PAGE.set(page);
    // SAFETY: this window and its own controls.
    unsafe {
        PAGED.with_borrow(|paged| {
            for &(h, p) in paged {
                ShowWindow(h, if p == page { SW_SHOW } else { SW_HIDE });
            }
        });
        InvalidateRect(parent, std::ptr::null(), 1);
    }
    refresh_sidebar();
}

/// Redraws the sidebar entries (their values follow the controls).
fn refresh_sidebar() {
    if let Some(ui) = UI.get() {
        for b in ui.pages {
            // SAFETY: this window's own buttons.
            unsafe { InvalidateRect(b, std::ptr::null(), 0) };
        }
    }
}

fn countdown_text(tag: &str, left: u32) -> String {
    format!("Dekubi X {tag} found: updating in {left} s (Cancel update to stay on this version).")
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
        // The exe's icon resource 1 (dekubi.rc) for the title bar and the taskbar.
        let icon = LoadIconW(instance, std::ptr::without_provenance(1));
        SendMessageW(hwnd, WM_SETICON, ICON_BIG as WPARAM, icon as LPARAM);
        SendMessageW(hwnd, WM_SETICON, ICON_SMALL as WPARAM, icon as LPARAM);

        let saved = settings_file()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .unwrap_or_default();
        build_controls(hwnd, instance, &load(&saved));
        ShowWindow(hwnd, SW_SHOW);
        if let Some(install) = update::install_dir() {
            update::clean_after_update(&install);
        }
        if update::asked(read_value(&saved, "update_check").as_deref()) {
            let target = hwnd as usize;
            std::thread::spawn(move || {
                if let Some(found) = update::newer() {
                    let boxed = Box::into_raw(Box::new(found));
                    // SAFETY: the window frees the box on `WM_UPDATE`.
                    PostMessageW(target as HWND, WM_UPDATE, 0, boxed as LPARAM);
                }
            });
        }

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if IsDialogMessageW(hwnd, &msg) == 0 {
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
            combos: [std::ptr::null_mut(); 8],
            checks: [std::ptr::null_mut(); 10],
            last_run: std::ptr::null_mut(),
            status: std::ptr::null_mut(),
            bar: std::ptr::null_mut(),
            buttons: [std::ptr::null_mut(); 4],
            update: std::ptr::null_mut(),
            pages: [std::ptr::null_mut(); 6],
            font_title,
            font_sub,
            font_body,
            font_bold,
        };
        for (i, name) in PAGES.iter().enumerate() {
            ui.pages[i] = make(
                button.as_ptr(),
                name,
                BS_OWNERDRAW as u32 | WS_TABSTOP,
                ID_PAGE + i as i32,
                10,
                76 + 52 * i as i32,
                SIDE_W - 20,
                46,
            );
        }
        // Each page's rows stack from the card's top: combos 40 px, check boxes 30 px.
        let mut paged: Vec<(HWND, usize)> = Vec::new();
        let mut next_y = [CARD1_RECT.top + 16; 6];
        let row_x = CONTENT_X + 16;
        for i in 0..TABLES.len() {
            let page = COMBO_PAGE[i];
            let y = next_y[page];
            next_y[page] += 40;
            let l = make(label.as_ptr(), LABELS[i], SS_LEFT, 0, row_x, y + 4, 220, 22);
            let c = make(
                combo.as_ptr(),
                "",
                CBS_DROPDOWNLIST as u32 | WS_VSCROLL | WS_TABSTOP,
                ID_COMBO + i as i32,
                CONTENT_X + 250,
                y,
                MAIN_W - CONTENT_X - 290,
                220,
            );
            paged.extend([(l, page), (c, page)]);
            SetWindowTheme(c, dark_cfd.as_ptr(), std::ptr::null());
            for (_, shown) in TABLES[i] {
                SendMessageW(c, CB_ADDSTRING, 0, wide(shown).as_ptr() as LPARAM);
            }
            SendMessageW(c, CB_SETCURSEL, choice.combos[i], 0);
            ui.combos[i] = c;
        }
        let checks = [
            ("Precompile shaders", choice.precompile),
            ("Load mods (mods folder)", choice.mods),
            ("Borderless fullscreen", choice.borderless),
            ("Skip intro movie", choice.skip_intro),
            ("Skip logo movies", choice.skip_logos),
            ("Dynamic FPS", choice.dynamic_fps),
            ("Smooth frame pacing (FG)", choice.even_pacing),
            ("Dynamic VRAM (Auto mip drop)", choice.dynamic_vram),
            ("Boost recording threads (6-8 cores)", choice.record_priority),
            ("Rain fix (missing rain in free roam)", choice.rain_fix),
        ];
        for (i, (text, on)) in checks.into_iter().enumerate() {
            let page = CHECK_PAGE[i];
            let y = next_y[page];
            next_y[page] += 30;
            let c = make(
                button.as_ptr(),
                text,
                BS_AUTOCHECKBOX as u32 | WS_TABSTOP,
                ID_CHECK + i as i32,
                row_x,
                y,
                300,
                22,
            );
            SendMessageW(c, BM_SETCHECK, usize::from(on), 0);
            // Unthemed, so WM_CTLCOLORBTN's light text shows on the dark card surface.
            SetWindowTheme(c, none.as_ptr(), none.as_ptr());
            ui.checks[i] = c;
            paged.push((c, page));
        }
        // Page buttons (Game: Locate, Pagefile; Mods: Mod DLL) and the notes of Mods and Controls.
        let page_button = |text: &str, id: i32, page: usize, x: i32| {
            make(
                button.as_ptr(),
                text,
                BS_OWNERDRAW as u32 | WS_TABSTOP,
                id,
                x,
                next_y[page] + 6,
                130,
                32,
            )
        };
        ui.buttons[2] = page_button("Locate game...", ID_LOCATE, 0, row_x);
        let pagefile = page_button("Pagefile", ID_PAGEFILE, 0, row_x + 140);
        let mod_dll = page_button("Mod DLL...", ID_MOD_DLL, 4, row_x);
        paged.extend([(ui.buttons[2], 0), (pagefile, 0), (mod_dll, 4)]);
        let note = |text: &str, y: i32| {
            make(
                label.as_ptr(),
                text,
                SS_LEFT,
                0,
                row_x,
                y,
                CARD1_RECT.right - row_x - 16,
                CARD1_RECT.bottom - y - 10,
            )
        };
        let mods_note = note(MODS_TEXT, next_y[4] + 52);
        let controls_note = note(CONTROLS_TEXT, next_y[5]);
        paged.extend([(mods_note, 4), (controls_note, 5)]);
        PAGED.set(paged);
        ui.last_run = make(
            label.as_ptr(),
            &last_run_line(),
            SS_LEFT,
            0,
            CONTENT_X + 14,
            CARD3_RECT.top + 11,
            MAIN_W - CONTENT_X - 48,
            20,
        );
        SendMessageW(ui.last_run, WM_SETFONT, font_sub as WPARAM, 1);
        ui.status = make(
            label.as_ptr(),
            &status_for_choice(choice, commit_limit_gb(), gpu_vram_bytes()),
            SS_LEFT,
            0,
            CONTENT_X,
            392,
            MAIN_W - CONTENT_X - 20,
            38,
        );
        ui.bar = make(
            PROGRESS_CLASS,
            "",
            0,
            0,
            CONTENT_X,
            436,
            MAIN_W - CONTENT_X - 20,
            12,
        );
        SetWindowTheme(ui.bar, none.as_ptr(), none.as_ptr());
        SendMessageW(ui.bar, PBM_SETBKCOLOR, 0, SURFACE as LPARAM);
        SendMessageW(ui.bar, PBM_SETBARCOLOR, 0, EMERALD as LPARAM);

        // Primary Play button + Precompile + Quit under the page.
        let bottom = |text: &str, id: i32, x: i32, w: i32| {
            make(
                button.as_ptr(),
                text,
                BS_OWNERDRAW as u32 | WS_TABSTOP,
                id,
                x,
                462,
                w,
                36,
            )
        };
        ui.buttons[0] = bottom("Play", ID_PLAY, CONTENT_X, 250);
        ui.buttons[1] = bottom("Precompile", ID_PRECOMPILE, CONTENT_X + 260, 130);
        ui.buttons[3] = bottom("Quit", ID_QUIT, MAIN_W - 150, 130);
        // "Update now" at the foot of the sidebar.
        ui.update = make(
            button.as_ptr(),
            "Update now",
            BS_OWNERDRAW as u32 | WS_TABSTOP,
            ID_UPDATE,
            10,
            464,
            SIDE_W - 20,
            32,
        );
        ShowWindow(ui.update, SW_HIDE);
        UI.set(Some(ui));
        show_page(parent, 0);
    }
}

/// What the controls show now.
fn read_choice(ui: &Ui) -> Choice {
    // SAFETY: messages to this window's own controls.
    let (combos, check) = unsafe {
        let combos: [usize; 8] = std::array::from_fn(|i| {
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
        precompile: check(0),
        mods: check(1),
        borderless: check(2),
        skip_intro: check(3),
        skip_logos: check(4),
        dynamic_fps: check(5),
        even_pacing: check(6),
        dynamic_vram: check(7),
        record_priority: check(8),
        rain_fix: check(9),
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

/// The title: beside this program, or the one picked before; else the folders under this
/// program's, else the user picks it.
fn find_game(owner: HWND, settings_text: &str) -> Option<(PathBuf, bool)> {
    let here = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let saved = read_value(settings_text, K_GAME).map(PathBuf::from);
    let found = [Some(here.join(GAME)), saved]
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
            "No {GAME} beside this program ({}).\n\nPick it in the next window.",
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

/// Warning shown when Series X is picked on a card with 8 GB or less: its memory
/// profile overruns the card (missing textures, then a driver crash). Not blocked.
fn console_vram_warning(console: &str, vram_bytes: Option<u64>) -> Option<String> {
    let vram = vram_bytes.filter(|&v| v <= FG_WARN_MAX_VRAM_BYTES)?;
    (console == "series-x").then(|| {
        let gb = (vram + (1 << 29)) >> 30;
        format!("Warning: Series X on {gb} GB VRAM may crash (use Series S)")
    })
}

/// Status line for the current launcher selection: the 8 GB Series X warning,
/// then the 8 GB 4x+ FG warning, then `ready_text`.
fn status_for_choice(choice: &Choice, limit_gb: Option<u64>, vram_bytes: Option<u64>) -> String {
    let console = TABLES[0].get(choice.combos[0]).map_or("", |&(v, _)| v);
    let fg = FRAMEGEN.get(choice.combos[3]).map_or("0", |&(v, _)| v);
    console_vram_warning(console, vram_bytes)
        .or_else(|| fg_vram_warning(fg, vram_bytes))
        .unwrap_or_else(|| ready_text(limit_gb))
}

/// "Update now": downloads and checks the newer release in a thread, then hands the swap
/// to the updater copy and exits. Only on this click, never on its own.
fn on_update(hwnd: HWND) {
    static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let (Some(tag), Some(install)) = (UPDATE_TAG.with_borrow(Clone::clone), update::install_dir())
    else {
        return;
    };
    let say = move |text: String| {
        let boxed = Box::into_raw(Box::new(text));
        // SAFETY: the window frees the box on `WM_LINE`.
        unsafe { PostMessageW(hwnd as HWND, WM_LINE, 0, boxed as LPARAM) };
    };
    if RUN.with_borrow(|r| r.child.is_some()) {
        return say("Update: close the game or the precompile first.".into());
    }
    if BUSY.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let target = hwnd as usize;
    std::thread::spawn(move || {
        let say = move |text: String| {
            let boxed = Box::into_raw(Box::new(text));
            // SAFETY: the window frees the box on `WM_LINE`.
            unsafe { PostMessageW(target as HWND, WM_LINE, 0, boxed as LPARAM) };
        };
        match update::prepare(&tag, &install, &say).and_then(|staged| {
            say("Update: restarting...".into());
            update::start_helper(&install, &staged)
        }) {
            Ok(()) => std::process::exit(0),
            Err(e) => {
                say(format!("Update failed: {e}"));
                BUSY.store(false, std::sync::atomic::Ordering::SeqCst);
            }
        }
    });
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

/// The version whose shaders the last precompile made (`on_press`).
const K_PRECOMPILED: &str = "DEKUBI_PRECOMPILED_VERSION";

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
    // The first Play of a new version precompiles once even with the box off: a release can change
    // the translated shaders, and pipelines made in play stall the picture.
    let new_version =
        read_value(&text, K_PRECOMPILED).as_deref() != Some(env!("CARGO_PKG_VERSION"));
    let precompile = choice.precompile || new_version;
    if precompile {
        lines.push((K_PRECOMPILED, env!("CARGO_PKG_VERSION").to_owned()));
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
    if play && !precompile {
        return start_game(hwnd, &game);
    }
    if let Err(e) = start_precompile(hwnd, &ui, &game, &saved, play) {
        message(hwnd, &format!("The precompile did not start: {e:#}"));
    }
}

/// The title's run: this program's `run <title> --execute`, with the environment the saved
/// choices give (`play::launch_env`) and Dekubi X's data folder where it applies.
fn title_command(game: &Path, saved: &str, preload: bool) -> std::io::Result<Command> {
    let console = TABLES[0][load(saved).combos[0]].0;
    let mut command = Command::new(std::env::current_exe()?);
    if preload {
        let dir = game.parent().ok_or_else(|| std::io::Error::other("Missing game folder"))?;
        command.arg("prepare-shaders").arg(dir.join("shaders.rpf")).arg("--pipelines");
    } else {
        command.arg("run").arg(game).arg("--execute");
    }
    command.args(["--console", console])
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    for (k, v) in play::launch_env(saved, preload) {
        match v {
            Some(v) => command.env(k, v),
            None => command.env_remove(k),
        };
    }
    // The child starts as this program does, so it knows its own data folder.
    if as_dekubi() {
        let var = |k: &str| std::env::var_os(k);
        if let Some(dir) = play::data_dir_default(
            true,
            var("LARP_DATA_DIR").as_deref(),
            var("DEKUBI_HOME").as_deref(),
            var("LOCALAPPDATA").as_deref(),
        ) {
            command.env("LARP_DATA_DIR", dir);
        }
    }
    Ok(command)
}

/// `run <title> --execute` beside no window, its output in `logs\dekubi-x-play-<time>.log`
/// (the Last Run line reads it); then this window closes.
fn start_game(hwnd: HWND, game: &Path) {
    let saved = settings_file()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .unwrap_or_default();
    let started = title_command(game, &saved, false).and_then(|mut command| {
        let log = log_dir().and_then(|dir| {
            std::fs::create_dir_all(&dir).ok()?;
            let secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            std::fs::File::create(dir.join(format!("dekubi-x-play-{secs}.log"))).ok()
        });
        match log.and_then(|f| f.try_clone().ok().map(|g| (f, g))) {
            Some((out, err)) => command.stdout(out).stderr(err),
            None => command.stdout(Stdio::null()).stderr(Stdio::null()),
        };
        command.spawn()
    });
    match started {
        // SAFETY: this window.
        Ok(_) => unsafe {
            DestroyWindow(hwnd);
        },
        Err(e) => message(hwnd, &format!("The game did not start: {e}")),
    }
}

/// The preload run of the title (`LARP_PRELOAD=1`) as a child process; its lines (stdout and
/// stderr together) come back as `WM_LINE` messages, its end as `WM_DONE`.
fn start_precompile(hwnd: HWND, ui: &Ui, game: &Path, saved: &str, play_after: bool) -> Result<()> {
    let mut command = title_command(game, saved, true)?;
    let (reader, writer) = std::io::pipe()?;
    command.stdout(writer.try_clone()?).stderr(writer);
    let child = command.spawn()?;
    // The command holds the write ends: drop it, so the reader sees the end.
    drop(command);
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
        for chunk in BufReader::new(reader).split(b'\n').map_while(|l| l.ok()) {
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
            let page = (dis.CtlID as i32 - ID_PAGE) as usize;
            if page < PAGES.len()
                && let Some(ui) = UI.get()
            {
                // SAFETY: `dis` is valid for this message.
                unsafe { draw_page(dis, page, &ui) };
                return 1;
            }
            let primary = dis.CtlID as i32 == ID_PLAY;
            let font = UI.get().map_or(std::ptr::null_mut(), |ui| {
                if primary { ui.font_bold } else { ui.font_body }
            });
            // SAFETY: `dis` is valid for this message.
            unsafe { draw_button(dis, primary, font) };
            1
        }
        WM_COMMAND if (wp >> 16) as u32 == CBN_SELCHANGE => {
            refresh_sidebar();
            if matches!((wp & 0xffff) as i32 - ID_COMBO, 0 | 3)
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
                id if (ID_PAGE..ID_PAGE + PAGES.len() as i32).contains(&id) => {
                    show_page(hwnd, (id - ID_PAGE) as usize);
                }
                id if id == ID_CHECK + 1 => refresh_sidebar(),
                ID_PLAY => on_press(hwnd, true),
                ID_PRECOMPILE => on_press(hwnd, false),
                ID_LOCATE => on_locate(hwnd),
                ID_MOD_DLL => on_mod_dll(hwnd),
                ID_UPDATE if COUNTDOWN.get() > 0 => {
                    COUNTDOWN.set(0);
                    // SAFETY: this window's timer.
                    unsafe { KillTimer(hwnd, TIMER_UPDATE) };
                    if let Some(ui) = UI.get() {
                        set_text(ui.update, "Update now");
                        set_text(ui.status, "Update postponed: Update now installs it.");
                    }
                }
                ID_UPDATE => on_update(hwnd),
                ID_PAGEFILE => {
                    let _ = Command::new("control.exe")
                        .args(["sysdm.cpl,,3"])
                        .creation_flags(CREATE_NO_WINDOW)
                        .spawn();
                }
                ID_QUIT => {
                    stop_precompile();
                    // SAFETY: this window.
                    unsafe { DestroyWindow(hwnd) };
                }
                _ => {}
            }
            0
        }
        WM_TIMER if wp == TIMER_UPDATE => {
            let left = COUNTDOWN.get().saturating_sub(1);
            COUNTDOWN.set(left);
            if left == 0 {
                // SAFETY: this window's timer.
                unsafe { KillTimer(hwnd, TIMER_UPDATE) };
                if let Some(ui) = UI.get() {
                    set_text(ui.update, "Update now");
                }
                on_update(hwnd);
            } else if let (Some(ui), Some(tag)) = (UI.get(), UPDATE_TAG.with_borrow(Clone::clone)) {
                set_text(ui.status, &countdown_text(&tag, left));
            }
            0
        }
        WM_UPDATE => {
            // SAFETY: the box the update check made for this message.
            let (tag, page) = *unsafe { Box::from_raw(lp as *mut (String, String)) };
            // Only a portable Dekubi X.exe updates itself (never a build tree's larp.exe).
            set_text(
                hwnd,
                &format!(
                    "Dekubi X {} - update {tag} available",
                    env!("CARGO_PKG_VERSION")
                ),
            );
            if update::install_dir().is_some()
                && let Some(ui) = UI.get()
            {
                // Automatic: install after a short countdown the player can cancel.
                UPDATE_TAG.set(Some(tag.clone()));
                COUNTDOWN.set(UPDATE_COUNTDOWN_S);
                set_text(ui.update, "Cancel update");
                set_text(ui.status, &countdown_text(&tag, UPDATE_COUNTDOWN_S));
                // SAFETY: this window and its button.
                unsafe {
                    ShowWindow(ui.update, SW_SHOW);
                    SetTimer(hwnd, TIMER_UPDATE, 1000, None);
                }
                return 0;
            }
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
                    MessageBoxW(
                        hwnd,
                        body.as_ptr(),
                        caption.as_ptr(),
                        MB_YESNO | MB_ICONINFORMATION,
                    )
                };
                if answer == IDYES {
                    let _ = std::process::Command::new("explorer.exe")
                        .arg(&page)
                        .spawn();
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
        assert!(fg_vram_warning("6", Some(6 * GIB)).is_some());
        assert!(fg_vram_warning("3", Some(8 * GIB)).is_none());
        assert!(fg_vram_warning("0", Some(8 * GIB)).is_none());
        assert!(fg_vram_warning("4", Some(12 * GIB)).is_none());
        assert!(fg_vram_warning("4", None).is_none());
    }

    #[test]
    fn console_vram_warning_flags_series_x_on_8gb_or_less() {
        const GIB: u64 = 1 << 30;
        assert!(console_vram_warning("series-x", Some(8 * GIB)).is_some());
        assert!(console_vram_warning("series-s", Some(8 * GIB)).is_none());
        assert!(console_vram_warning("series-x", Some(12 * GIB)).is_none());
        assert!(console_vram_warning("series-x", None).is_none());
    }

    #[test]
    fn progress_lines() {
        assert_eq!(parse_progress("PROGRESS 25/100"),Some(25));
        assert_eq!(parse_progress("PROGRESS 0/0"),None);
        let line = "24000 shaders in the cache, file 27 of 34 (79 %, 84 % of bytes), 2 s";
        assert_eq!(parse_progress(line), Some(79));
        assert_eq!(parse_progress("24000 of 30000, 12 s"), Some(80));
        assert_eq!(parse_progress("2263 to make, 8 processes"), None);
    }

    #[test]
    fn last_run_summary_counts_play_windows() {
        let log = "\
00:37:01.000  INFO larp_gpu::host: 22.0 fps, 45.4 ms/frame (1.0 ms preparing), 2000 draws/frame; dropped\n\
00:37:02.000  INFO larp_gpu::host: 20.0 fps, 50.0 ms/frame (1.0 ms preparing), 2100 draws/frame; dropped\n\
00:37:03.000  INFO larp_gpu::host: 14.0 fps, 71.4 ms/frame (1.0 ms preparing), 1900 draws/frame; dropped\n\
00:37:04.000  INFO larp_gpu::host: 60.0 fps, 16.7 ms/frame (1.0 ms preparing), 15 draws/frame; dropped\n";
        let s = summarize_play_log(log).unwrap();
        assert!(s.contains("20.0 fps median"), "{s}");
        assert!(s.contains("14.0 p10"), "{s}");
        assert!(s.contains("33% under 15 fps"), "{s}");
        assert_eq!(summarize_play_log("nothing here"), None);
    }
}
