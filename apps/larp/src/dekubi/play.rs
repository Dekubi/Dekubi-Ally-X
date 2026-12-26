// Ported from Dekubi-Ally-X (github.com/Dekubi/Dekubi-Ally-X, GPL-3.0-or-later), based on
// larp/larpcity (GPL-3.0-or-later).
//! What the launcher hands the title: the saved choices (`dekubi-settings.txt`, `KEY=VALUE`
//! lines) turned into the `LARP_*` environment of `larp run --execute`, and where Dekubi X
//! keeps its data. No Windows calls: tested below.

use std::ffi::OsStr;
use std::path::PathBuf;

// The settings file's keys. The `DEKUBI_MENU_*` spellings are those Dekubi X has always
// saved, so an existing file keeps its choices.
pub const K_CONSOLE: &str = "DEKUBI_MENU_CONSOLE";
pub const K_RES: &str = "DEKUBI_MENU_RES";
pub const K_UPSCALE: &str = "DEKUBI_MENU_DLSS";
pub const K_FRAMEGEN: &str = "DEKUBI_MENU_FRAMEGEN";
pub const K_FG_TYPE: &str = "DEKUBI_MENU_FG_TYPE";
pub const K_PRECOMPILE: &str = "DEKUBI_LAUNCHER_PRECOMPILE";
pub const K_MODS: &str = "DEKUBI_LAUNCHER_MODS";
pub const K_SKIP_INTRO: &str = "DEKUBI_SKIP_INTRO";
pub const K_SKIP_LOGOS: &str = "DEKUBI_SKIP_LOGOS";
pub const K_BORDERLESS: &str = "DEKUBI_LAUNCHER_BORDERLESS";
pub const K_MOD_DLL: &str = "DEKUBI_MOD_DLL";
pub const K_GAME: &str = "DEKUBI_LAUNCHER_GAME";
pub const K_HDR: &str = "DEKUBI_MENU_HDR";
pub const K_WINDOW_FILTER: &str = "DEKUBI_WINDOW_FILTER";
pub const K_DYNFPS: &str = "DEKUBI_LAUNCHER_DYNFPS";
pub const K_RAIN_FIX: &str = "DEKUBI_LAUNCHER_RAIN_FIX";
pub const K_EVEN_PACING: &str = "DEKUBI_LAUNCHER_EVEN_PACING";
pub const K_DYNAMIC_VRAM: &str = "DEKUBI_LAUNCHER_DYNAMIC_VRAM";
pub const K_RECORD_PRIORITY: &str = "DEKUBI_LAUNCHER_RECORD_PRIORITY";
pub const K_REFLEX: &str = "DEKUBI_MENU_REFLEX";

/// (saved value, shown text) of each combo box.
pub const CONSOLES: [(&str, &str); 2] = [("series-x", "Series X"), ("series-s", "Series S")];
pub const RESOLUTIONS: [(&str, &str); 3] = [("1440", "1440p"), ("1080", "1080p"), ("4k", "4K")];
pub const UPSCALING: [(&str, &str); 14] = [
    ("off", "Off"),
    ("dlaa", "DLAA (native)"),
    ("quality", "Quality"),
    ("balanced", "Balanced"),
    ("performance", "Performance"),
    ("ultraperformance", "Ultra performance"),
    ("rr-quality", "Ray Reconstruction · Quality"),
    ("rr-performance", "Ray Reconstruction · Performance"),
    ("xess-quality", "XeSS · Quality"),
    ("xess-balanced", "XeSS · Balanced"),
    ("xess-performance", "XeSS · Performance"),
    ("dekubi-quality", "Dekubi temporal · Quality"),
    ("dekubi-balanced", "Dekubi temporal · Balanced"),
    ("dekubi-performance", "Dekubi temporal · Performance"),
];
pub const FRAMEGEN: [(&str, &str); 6] = [
    ("0", "Off"),
    ("2", "2x"),
    ("3", "3x"),
    ("4", "4x"),
    ("5", "5x"),
    ("6", "6x"),
];
pub const FG_TYPES: [(&str, &str); 7] = [
    ("auto", "Auto"),
    ("dlss", "DLSS-G / MFG"),
    ("fsr", "FSR-FG"),
    ("mvfg", "MVFG (Any GPU)"),
    ("xess", "XeSS-FG"),
    ("anr", "ANR-FG (Any GPU)"),
    ("lsfg", "LSFG (Any GPU)"),
];

/// HDR / RenoDX: what the title is given for its colour (see `launch_env`).
pub const HDR: [(&str, &str); 5] = [
    ("off", "Off"),
    ("renodx-sdr", "RenoDX SDR"),
    ("renodx-hdr", "RenoDX HDR"),
    ("hdr10", "Native HDR10"),
    ("hdr-renodrt", "HDR10 + RenoDRT (before HUD)"),
];

/// Window scaling / sharpening filter (`DEKUBI_WINDOW_FILTER`, 16 modes).
pub const WINDOW_FILTER: [(&str, &str); 16] = [
    ("bilinear", "Bilinear (default)"),
    ("nearest", "Nearest"),
    ("bicubic", "Bicubic"),
    ("gaussian", "Gaussian"),
    ("scalefx", "ScaleFX"),
    ("fsr1", "FSR 1"),
    ("lanczos", "Lanczos"),
    ("spline1", "Spline1"),
    ("area", "Area"),
    ("mmpx", "MMPX"),
    ("rcas", "RCAS"),
    ("cas", "CAS"),
    ("hermite", "Hermite"),
    ("xbrz", "xBRZ"),
    ("jinc", "Jinc"),
    ("dekubi-spatial", "Dekubi spatial"),
];

/// NVIDIA Reflex / Reflex 2 (Frame Warp) mode (`DEKUBI_MENU_REFLEX`).
pub const REFLEX: [(&str, &str); 5] = [
    ("off", "Off"),
    ("on", "Reflex On"),
    ("boost", "Reflex On + Boost"),
    ("reflex2", "Reflex 2 (Frame Warp)"),
    ("reflex2-boost", "Reflex 2 + Boost"),
];

pub const TABLES: [&[(&str, &str)]; 8] = [
    &CONSOLES,
    &RESOLUTIONS,
    &UPSCALING,
    &FRAMEGEN,
    &FG_TYPES,
    &HDR,
    &WINDOW_FILTER,
    &REFLEX,
];
pub const LABELS: [&str; 8] = [
    "Console",
    "Resolution",
    "Upscaling",
    "Frame generation",
    "Frame gen type",
    "HDR / RenoDX",
    "Window filter",
    "NVIDIA Reflex",
];
/// Where each combo starts when nothing is saved (an index into its table).
pub const DEFAULTS: [usize; 8] = [0, 0, 2, 0, 0, 0, 0, 1];

/// The console combo's default (an index into `CONSOLES`) by the card's dedicated memory and
/// system RAM in MB: Series S on <= 8 GB cards or <= 16.5 GB RAM, where Series X overruns memory;
/// else Series X. A saved choice always wins over it (`load`).
pub fn default_console(vram_mb: Option<u64>, ram_mb: Option<u64>) -> usize {
    const MAX_SERIES_S_VRAM_MB: u64 = 8 * 1024;
    const MAX_SERIES_S_RAM_MB: u64 = 16 * 1024 + 512; // 16.5 GiB
    usize::from(
        vram_mb.is_some_and(|mb| mb <= MAX_SERIES_S_VRAM_MB)
            || ram_mb.is_some_and(|mb| mb <= MAX_SERIES_S_RAM_MB),
    )
}

/// Total installed physical RAM in MB; `None` when unknown.
#[cfg(all(windows, not(test)))]
fn ram_mb() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    static RAM: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
    *RAM.get_or_init(|| {
        let mut mem = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..unsafe { std::mem::zeroed() }
        };
        // SAFETY: `dwLength` is initialized to the struct's exact size.
        (unsafe { GlobalMemoryStatusEx(&mut mem) } != 0 && mem.ullTotalPhys > 0)
            .then_some(mem.ullTotalPhys >> 20)
    })
}

#[cfg(not(all(windows, not(test))))]
fn ram_mb() -> Option<u64> {
    None
}

/// The largest dedicated memory of a hardware adapter, in MB (DXGI); `None` when unknown.
#[cfg(all(windows, not(test)))]
fn vram_mb() -> Option<u64> {
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1,
    };
    static VRAM: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
    *VRAM.get_or_init(|| {
        // SAFETY: plain DXGI factory and adapter queries.
        let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
        (0..)
            .map_while(|i| unsafe { factory.EnumAdapters1(i) }.ok())
            .filter_map(|a| unsafe { a.GetDesc1() }.ok())
            .filter(|d| d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0)
            .map(|d| d.DedicatedVideoMemory as u64 >> 20)
            .max()
    })
}

/// Tests and other systems: unknown, so the defaults stay fixed.
#[cfg(not(all(windows, not(test))))]
fn vram_mb() -> Option<u64> {
    None
}

/// What the window shows: an index into each of `TABLES`, and the check boxes.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub combos: [usize; 8],
    pub precompile: bool,
    pub mods: bool,
    pub skip_intro: bool,
    pub skip_logos: bool,
    pub borderless: bool,
    pub dynamic_fps: bool,
    pub even_pacing: bool,
    pub dynamic_vram: bool,
    pub record_priority: bool,
    pub rain_fix: bool,
}

/// The value of `key`: the last line that names it, trimmed.
pub fn read_value(text: &str, key: &str) -> Option<String> {
    text.lines()
        .filter_map(|l| l.split_once('='))
        .rfind(|(k, _)| k.trim() == key)
        .map(|(_, v)| v.trim().to_owned())
}

/// `text` with each of `updates` written: over the first line of its key (later lines of
/// the same key go), else at the end. Comments and other keys are kept as they are.
pub fn merge(text: &str, updates: &[(&str, String)]) -> String {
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
    for (k, v) in updates
        .iter()
        .enumerate()
        .filter(|(i, _)| !done[*i])
        .map(|(_, u)| u)
    {
        out.push_str(&format!("{k}={v}{eol}"));
    }
    out
}

/// The window's choices from the saved file (the defaults where a key is missing or has a
/// value the window does not offer).
pub fn load(text: &str) -> Choice {
    let keys = [
        K_CONSOLE,
        K_RES,
        K_UPSCALE,
        K_FRAMEGEN,
        K_FG_TYPE,
        K_HDR,
        K_WINDOW_FILTER,
        K_REFLEX,
    ];
    let mut combos = DEFAULTS;
    combos[0] = default_console(vram_mb(), ram_mb());
    for (i, key) in keys.iter().enumerate() {
        let saved = read_value(text, key);
        if let Some(n) = TABLES[i]
            .iter()
            .position(|(v, _)| Some(*v) == saved.as_deref())
        {
            combos[i] = n;
        }
    }
    let on = |key: &str, default: bool| read_value(text, key).map_or(default, |v| v == "1");
    Choice {
        combos,
        precompile: on(K_PRECOMPILE, true),
        mods: on(K_MODS, true),
        skip_intro: on(K_SKIP_INTRO, false),
        skip_logos: on(K_SKIP_LOGOS, false),
        borderless: on(K_BORDERLESS, true),
        dynamic_fps: on(K_DYNFPS, false),
        even_pacing: on(K_EVEN_PACING, false),
        dynamic_vram: on(K_DYNAMIC_VRAM, false),
        record_priority: on(K_RECORD_PRIORITY, false),
        rain_fix: on(K_RAIN_FIX, true),
    }
}

/// The lines the window owns, for `merge`.
pub fn updates(c: &Choice) -> Vec<(&'static str, String)> {
    let value = |i: usize| TABLES[i][c.combos[i]].0.to_owned();
    let flag = |b: bool| if b { "1" } else { "0" }.to_owned();
    vec![
        (K_CONSOLE, value(0)),
        (K_RES, value(1)),
        (K_UPSCALE, value(2)),
        (K_FRAMEGEN, value(3)),
        (K_FG_TYPE, value(4)),
        (K_HDR, value(5)),
        (K_WINDOW_FILTER, value(6)),
        (K_REFLEX, value(7)),
        (K_PRECOMPILE, flag(c.precompile)),
        (K_MODS, flag(c.mods)),
        (K_SKIP_INTRO, flag(c.skip_intro)),
        (K_SKIP_LOGOS, flag(c.skip_logos)),
        (K_BORDERLESS, flag(c.borderless)),
        (K_DYNFPS, flag(c.dynamic_fps)),
        (K_EVEN_PACING, flag(c.even_pacing)),
        (K_DYNAMIC_VRAM, flag(c.dynamic_vram)),
        (K_RECORD_PRIORITY, flag(c.record_priority)),
        (K_RAIN_FIX, flag(c.rain_fix)),
    ]
}

/// The environment of the title for these choices: `(variable, value)`, `None` removing the
/// variable (so one the user's own environment holds cannot fight the choice).
/// `preload` makes it a pipeline preload run (`LARP_PRELOAD=1`: it exits before any input).
pub fn launch_env(text: &str, preload: bool) -> Vec<(&'static str, Option<String>)> {
    let c = load(text);
    let value = |i: usize| TABLES[i][c.combos[i]].0;
    let some = |s: &str| Some(s.to_owned());
    let flag = |on: bool| on.then(|| "1".to_owned());
    let mut env: Vec<(&'static str, Option<String>)> = vec![
        (
            "LARP_RESOLUTION",
            some(match value(1) {
                "1080" => "1920x1080",
                "4k" => "3840x2160",
                _ => "2560x1440",
            }),
        ),
        ("LARP_PRELOAD", flag(preload)),
        ("LARP_NO_MODS", flag(!c.mods)),
        ("LARP_SKIP_INTRO", flag(c.skip_intro)),
        ("LARP_SKIP_BINK", flag(c.skip_logos)),
        (
            "LARP_DISPLAY_MODE",
            some(if c.borderless {
                "borderless"
            } else {
                "windowed"
            }),
        ),
    ];
    // Upscaling: off is the title's own; else the layer picks DLSS or FSR where ready.
    let (upscaler, scale) = match value(2) {
        "off" => (some("off"), None),
        "dlaa" => (None, some("native")),
        "ultraperformance" => (None, some("ultra performance")),
        // DLSS Ray Reconstruction: Super Resolution stands in where it cannot run.
        "rr-quality" => (some("dlss-rr"), some("quality")),
        "rr-performance" => (some("dlss-rr"), some("performance")),
        // Intel XeSS DX12 (bundled libxess.dll, SM 6.4+ any GPU).
        "xess-quality" => (some("xess"), some("quality")),
        "xess-balanced" => (some("xess"), some("balanced")),
        "xess-performance" => (some("xess"), some("performance")),
        // Dekubi temporal (built-in HLSL compute, any D3D12 GPU).
        "dekubi-quality" => (some("dekubi-temporal"), some("quality")),
        "dekubi-balanced" => (some("dekubi-temporal"), some("balanced")),
        "dekubi-performance" => (some("dekubi-temporal"), some("performance")),
        mode => (None, some(mode)),
    };
    let rr = upscaler.as_deref() == Some("dlss-rr");
    env.push(("LARP_RR", rr.then(|| "on".to_owned())));
    env.push(("LARP_UPSCALER", if rr { some("dlss") } else { upscaler }));
    env.push(("LARP_UPSCALER_SCALE", scale));
    let wf = value(6);
    env.push(("DEKUBI_WINDOW_FILTER", (wf != "bilinear").then(|| wf.to_owned())));
    let (reflex_env, frame_warp) = match value(7) {
        "off" => (some("off"), false),
        "boost" => (some("boost"), false),
        "reflex2" => (some("reflex 2"), true),
        "reflex2-boost" => (some("reflex 2 + boost"), true),
        _ => (some("on"), false),
    };
    env.push(("LARP_REFLEX", reflex_env));
    env.push(("LARP_FRAME_WARP", flag(frame_warp)));
    env.extend(frame_gen_env(value(4), value(3).parse().unwrap_or(0)));
    // Dynamic FPS, smooth pacing, dynamic VRAM, record priority, and HDR / RenoDX.
    env.push(("DEKUBI_DYNAMIC_FPS", flag(c.dynamic_fps)));
    env.push(("LARP_FRAME_PACING", some(if c.even_pacing { "on" } else { "off" })));
    // On without the variable; F10 changes it live.
    env.push(("LARP_RAIN_FIX", (!c.rain_fix).then(|| "0".to_owned())));
    env.push(("LARP_DYNAMIC_VRAM", flag(c.dynamic_vram)));
    env.push(("LARP_OPT_RECORD_PRIORITY", flag(c.record_priority)));
    match value(5) {
        "renodx-sdr" => env.push(("DEKUBI_RENODX", some("sdr"))),
        "renodx-hdr" => {
            env.push(("DEKUBI_RENODX", some("hdr")));
            env.push(("LARP_HDR", some("1")));
        }
        "hdr10" => env.push(("LARP_HDR", some("1"))),
        "hdr-renodrt" => {
            env.push(("LARP_HDR", some("1")));
            env.push(("LARP_HDR_TONEMAP", some("renodrt")));
        }
        _ => {}
    }
    // The mod DLL the launcher picked (the F10/F5 menu of a later stage loads it).
    if let Some(dll) = read_value(text, K_MOD_DLL).filter(|v| !v.is_empty()) {
        env.push((K_MOD_DLL, Some(dll)));
    }
    env
}

/// Frame generation: `kind` is a `FG_TYPES` value, `mult` 0 (off) or 2..=6. The DLSS, FSR and
/// MVFG kinds are larp's own (`LARP_FRAME_GENERATION`, `LARP_FRAME_GENERATOR`); XeSS-FG is
/// `LARP_XESS_FG`; ANR-FG and LSFG are `DEKUBI_ANR_FG` (`anr`/`lsfg`) with `DEKUBI_ANR_FG_MULT`
/// (2..=4), as Dekubi X has always set them. The kinds that are not larp's own leave larp's
/// frame generation off.
pub fn frame_gen_env(kind: &str, mult: u32) -> Vec<(&'static str, Option<String>)> {
    let on = mult >= 2;
    let own = matches!(kind, "auto" | "dlss" | "fsr" | "mvfg");
    let mut env = vec![
        (
            "LARP_FRAME_GENERATION",
            Some(if own && on {
                format!("{mult}x")
            } else {
                "off".to_owned()
            }),
        ),
        (
            "LARP_FRAME_GENERATOR",
            (own && kind != "auto").then(|| kind.to_owned()),
        ),
        (
            "LARP_XESS_FG",
            // xefg reads the multiplier itself (2..=4; anything else is off).
            (kind == "xess" && on).then(|| mult.clamp(2, 4).to_string()),
        ),
        (
            "DEKUBI_ANR_FG",
            (matches!(kind, "anr" | "lsfg") && on).then(|| kind.to_owned()),
        ),
        (
            "DEKUBI_ANR_FG_MULT",
            (matches!(kind, "anr" | "lsfg") && on).then(|| mult.clamp(2, 4).to_string()),
        ),
    ];
    // The native unlocker is what lets DLSS generate 3x and more on cards that cannot alone.
    if kind == "dlss" && mult >= 3 {
        env.push(("LARP_MFG_UNLOCKER", Some("1".to_owned())));
    }
    env
}

/// `%LOCALAPPDATA%\DekubiX`, or the folder `DEKUBI_HOME` names.
pub fn home_dir(home: Option<&OsStr>, local: Option<&OsStr>) -> Option<PathBuf> {
    let set = |v: Option<&OsStr>| v.filter(|v| !v.is_empty()).map(PathBuf::from);
    set(home).or_else(|| set(local).map(|b| b.join("DekubiX")))
}

/// The launcher's settings file, `dekubi-settings.txt` in `home_dir`.
pub fn settings_file() -> Option<PathBuf> {
    let var = |k: &str| std::env::var_os(k);
    home_dir(
        var("DEKUBI_HOME").as_deref(),
        var("LOCALAPPDATA").as_deref(),
    )
    .map(|h| h.join("dekubi-settings.txt"))
}

/// Whether a program file stem is Dekubi X's (`Dekubi X`, `dekubi-x`).
pub fn is_dekubi_name(stem: &str) -> bool {
    stem.eq_ignore_ascii_case("Dekubi X") || stem.eq_ignore_ascii_case("dekubi-x")
}

/// The data folder to set as `LARP_DATA_DIR`: `<home>\data` (where Dekubi X's saves are, e.g.
/// `data\7952987A\saves`) when started as Dekubi X and `LARP_DATA_DIR` is not set (an empty
/// value is as unset). `None` leaves larp's own default. Nothing is moved or copied.
pub fn data_dir_default(
    as_dekubi: bool,
    current: Option<&OsStr>,
    home: Option<&OsStr>,
    local: Option<&OsStr>,
) -> Option<PathBuf> {
    if !as_dekubi || current.is_some_and(|v| !v.is_empty()) {
        return None;
    }
    home_dir(home, local).map(|h| h.join("data"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_cards_and_16gb_ram_default_to_series_s() {
        let series_s = CONSOLES.iter().position(|(v, _)| *v == "series-s").unwrap();
        let series_x = CONSOLES.iter().position(|(v, _)| *v == "series-x").unwrap();
        // <= 8 GB VRAM (e.g. RTX 5060 reports ~8151 MB) or <= 16.5 GB RAM: Series S.
        assert_eq!(default_console(Some(8151), Some(32768)), series_s);
        assert_eq!(default_console(Some(8192), Some(32768)), series_s);
        assert_eq!(default_console(Some(6144), Some(32768)), series_s);
        assert_eq!(default_console(Some(12288), Some(16384)), series_s);
        assert_eq!(default_console(Some(12288), Some(16896)), series_s);
        // > 8 GB VRAM and > 16.5 GB RAM (or unknown): Series X.
        assert_eq!(default_console(Some(8193), Some(16897)), series_x);
        assert_eq!(default_console(Some(12288), Some(32768)), series_x);
        assert_eq!(default_console(None, None), series_x);
        // A saved choice always wins over the default.
        assert_eq!(load("DEKUBI_MENU_CONSOLE=series-x").combos[0], series_x);
        assert_eq!(load("DEKUBI_MENU_CONSOLE=series-s").combos[0], series_s);
    }

    fn get(env: &[(&'static str, Option<String>)], key: &str) -> Option<String> {
        env.iter()
            .rfind(|(k, _)| *k == key)
            .and_then(|(_, v)| v.clone())
    }

    fn fg(kind: &str, mult: u32) -> Vec<(&'static str, Option<String>)> {
        frame_gen_env(kind, mult)
    }

    #[test]
    fn data_dir_defaults_to_the_dekubi_folder_only_as_dekubi_x() {
        let local = OsStr::new(r"C:\Users\u\AppData\Local");
        let want = PathBuf::from(r"C:\Users\u\AppData\Local")
            .join("DekubiX")
            .join("data");
        assert_eq!(
            data_dir_default(true, None, None, Some(local)),
            Some(want.clone())
        );
        assert_eq!(
            data_dir_default(true, Some(OsStr::new("")), None, Some(local)),
            Some(want)
        );
        // Set by the user: kept. Not Dekubi X: larp's own default.
        assert_eq!(
            data_dir_default(true, Some(OsStr::new(r"D:\d")), None, Some(local)),
            None
        );
        assert_eq!(data_dir_default(false, None, None, Some(local)), None);
        // DEKUBI_HOME moves the whole home; nothing to go by: no default.
        assert_eq!(
            data_dir_default(true, None, Some(OsStr::new(r"E:\dx")), Some(local)),
            Some(PathBuf::from(r"E:\dx").join("data"))
        );
        assert_eq!(data_dir_default(true, None, None, None), None);
        assert!(
            is_dekubi_name("Dekubi X") && is_dekubi_name("dekubi x") && !is_dekubi_name("larp")
        );
    }

    #[test]
    fn frame_gen_kinds_map_to_the_vars_of_their_stage() {
        let e = fg("auto", 3);
        assert_eq!(get(&e, "LARP_FRAME_GENERATION").as_deref(), Some("3x"));
        assert_eq!(get(&e, "LARP_FRAME_GENERATOR"), None);
        assert_eq!(get(&e, "LARP_MFG_UNLOCKER"), None);
        let e = fg("dlss", 4);
        assert_eq!(get(&e, "LARP_FRAME_GENERATOR").as_deref(), Some("dlss"));
        assert_eq!(get(&e, "LARP_MFG_UNLOCKER").as_deref(), Some("1"));
        assert_eq!(get(&fg("dlss", 2), "LARP_MFG_UNLOCKER"), None);
        assert_eq!(
            get(&fg("fsr", 2), "LARP_FRAME_GENERATOR").as_deref(),
            Some("fsr")
        );
        assert_eq!(
            get(&fg("mvfg", 6), "LARP_FRAME_GENERATOR").as_deref(),
            Some("mvfg")
        );
        assert_eq!(
            get(&fg("mvfg", 6), "LARP_FRAME_GENERATION").as_deref(),
            Some("6x")
        );
        // XeSS-FG: its own switch, larp's frame generation off.
        let e = fg("xess", 3);
        assert_eq!(get(&e, "LARP_XESS_FG").as_deref(), Some("3"));
        assert_eq!(get(&fg("xess", 6), "LARP_XESS_FG").as_deref(), Some("4"));
        assert_eq!(get(&e, "LARP_FRAME_GENERATION").as_deref(), Some("off"));
        assert_eq!(get(&e, "DEKUBI_ANR_FG"), None);
        // ANR-FG and LSFG: the name, and the multiplier up to 4.
        let e = fg("lsfg", 6);
        assert_eq!(get(&e, "DEKUBI_ANR_FG").as_deref(), Some("lsfg"));
        assert_eq!(get(&e, "DEKUBI_ANR_FG_MULT").as_deref(), Some("4"));
        assert_eq!(get(&e, "LARP_XESS_FG"), None);
        assert_eq!(
            get(&fg("anr", 2), "DEKUBI_ANR_FG_MULT").as_deref(),
            Some("2")
        );
        // Off: nothing on, whatever the kind.
        for (kind, _) in FG_TYPES {
            let e = fg(kind, 0);
            assert_eq!(
                get(&e, "LARP_FRAME_GENERATION").as_deref(),
                Some("off"),
                "{kind}"
            );
            for k in ["LARP_XESS_FG", "DEKUBI_ANR_FG", "DEKUBI_ANR_FG_MULT"] {
                assert_eq!(get(&e, k), None, "{kind} {k}");
            }
        }
    }

    #[test]
    fn hdr_and_dynamic_fps_map_to_the_environment() {
        let env = |text: &str| launch_env(text, false);
        let e = env("");
        assert_eq!(get(&e, "DEKUBI_DYNAMIC_FPS"), None);
        assert!(
            e.iter()
                .all(|(k, _)| *k != "LARP_HDR" && *k != "DEKUBI_RENODX")
        );
        let e = env("DEKUBI_LAUNCHER_DYNFPS=1
DEKUBI_MENU_HDR=renodx-sdr
");
        assert_eq!(get(&e, "DEKUBI_DYNAMIC_FPS").as_deref(), Some("1"));
        assert_eq!(get(&e, "DEKUBI_RENODX").as_deref(), Some("sdr"));
        assert_eq!(get(&e, "LARP_HDR"), None);
        let e = env("DEKUBI_MENU_HDR=renodx-hdr");
        assert_eq!(get(&e, "DEKUBI_RENODX").as_deref(), Some("hdr"));
        assert_eq!(get(&e, "LARP_HDR").as_deref(), Some("1"));
        let e = env("DEKUBI_MENU_HDR=hdr-renodrt");
        assert_eq!(get(&e, "LARP_HDR_TONEMAP").as_deref(), Some("renodrt"));
        assert_eq!(get(&e, "LARP_HDR").as_deref(), Some("1"));
        assert_eq!(get(&e, "DEKUBI_RENODX"), None);
        let e = env("DEKUBI_MENU_DLSS=rr-performance");
        assert_eq!(get(&e, "LARP_UPSCALER").as_deref(), Some("dlss"));
        assert_eq!(get(&e, "LARP_RR").as_deref(), Some("on"));
        assert_eq!(get(&e, "LARP_UPSCALER_SCALE").as_deref(), Some("performance"));
        let e = env("DEKUBI_MENU_HDR=hdr10");
        assert_eq!(get(&e, "DEKUBI_RENODX"), None);
        assert_eq!(get(&e, "LARP_HDR").as_deref(), Some("1"));
        // A value the window does not offer is Off.
        assert!(
            env("DEKUBI_MENU_HDR=bogus")
                .iter()
                .all(|(k, _)| *k != "LARP_HDR")
        );
    }

    #[test]
    fn choices_map_to_the_environment() {
        let text = "DEKUBI_MENU_RES=4k\r\nDEKUBI_MENU_DLSS=ultraperformance\r\nDEKUBI_MENU_FRAMEGEN=2\r\n\
                    DEKUBI_MENU_FG_TYPE=mvfg\r\nDEKUBI_LAUNCHER_MODS=0\r\nDEKUBI_SKIP_INTRO=1\r\n\
                    DEKUBI_MOD_DLL=C:\\m\\storymenu.dll\r\n";
        let e = launch_env(text, true);
        assert_eq!(get(&e, "LARP_RESOLUTION").as_deref(), Some("3840x2160"));
        assert_eq!(
            get(&e, "LARP_UPSCALER_SCALE").as_deref(),
            Some("ultra performance")
        );
        assert_eq!(get(&e, "LARP_UPSCALER"), None);
        assert_eq!(get(&e, "LARP_FRAME_GENERATION").as_deref(), Some("2x"));
        assert_eq!(get(&e, "LARP_FRAME_GENERATOR").as_deref(), Some("mvfg"));
        assert_eq!(get(&e, "LARP_PRELOAD").as_deref(), Some("1"));
        assert_eq!(get(&e, "LARP_NO_MODS").as_deref(), Some("1"));
        assert_eq!(get(&e, "LARP_SKIP_INTRO").as_deref(), Some("1"));
        assert_eq!(get(&e, "LARP_SKIP_BINK"), None);
        assert_eq!(get(&e, "LARP_DISPLAY_MODE").as_deref(), Some("borderless"));
        assert_eq!(
            get(&e, "DEKUBI_MOD_DLL").as_deref(),
            Some(r"C:\m\storymenu.dll")
        );
        // Nothing saved: the defaults.
        let d = launch_env("", false);
        assert_eq!(get(&d, "LARP_RESOLUTION").as_deref(), Some("2560x1440"));
        assert_eq!(get(&d, "LARP_UPSCALER_SCALE").as_deref(), Some("quality"));
        assert_eq!(get(&d, "LARP_FRAME_GENERATION").as_deref(), Some("off"));
        assert_eq!(get(&d, "LARP_PRELOAD"), None);
        assert_eq!(get(&d, "LARP_NO_MODS"), None);
        assert_eq!(get(&d, "DEKUBI_MOD_DLL"), None);
        assert_eq!(
            get(&launch_env("DEKUBI_MENU_RES=1080", false), "LARP_RESOLUTION").as_deref(),
            Some("1920x1080")
        );
        assert_eq!(
            get(&launch_env("DEKUBI_MENU_DLSS=off", false), "LARP_UPSCALER").as_deref(),
            Some("off")
        );
        assert_eq!(
            get(
                &launch_env("DEKUBI_MENU_DLSS=dlaa", false),
                "LARP_UPSCALER_SCALE"
            )
            .as_deref(),
            Some("native")
        );
    }

    #[test]
    fn merge_keeps_foreign_lines_and_replaces_ours_once() {
        let text = "# note\r\nDEKUBI_MENU_RES=1080\r\nDEKUBI_AMBIENT=0.8\r\nDEKUBI_MENU_RES=4k\r\n";
        let out = merge(
            text,
            &[
                ("DEKUBI_MENU_RES", "1440".into()),
                ("DEKUBI_LAUNCHER_MODS", "0".into()),
            ],
        );
        assert_eq!(
            out,
            "# note\r\nDEKUBI_MENU_RES=1440\r\nDEKUBI_AMBIENT=0.8\r\nDEKUBI_LAUNCHER_MODS=0\r\n"
        );
        // What the window writes, it reads back.
        let mut c = load("");
        c.combos = [1, 2, 4, 2, 6, 3, 6, 3];
        c.dynamic_fps = true;
        c.precompile = false;
        c.skip_logos = true;
        assert_eq!(load(&merge(&out, &updates(&c))), c);
        // Reflex 1 & Reflex 2 launcher mappings.
        let r2 = launch_env("DEKUBI_MENU_REFLEX=reflex2-boost", false);
        assert_eq!(get(&r2, "LARP_REFLEX").as_deref(), Some("reflex 2 + boost"));
        assert_eq!(get(&r2, "LARP_FRAME_WARP").as_deref(), Some("1"));
        let r1 = launch_env("DEKUBI_MENU_REFLEX=boost", false);
        assert_eq!(get(&r1, "LARP_REFLEX").as_deref(), Some("boost"));
        assert_eq!(get(&r1, "LARP_FRAME_WARP"), None);
    }
}
