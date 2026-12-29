//! F10 settings exchange. Read the original CNF-Larp [larp-settings] v1
//! format. Use separate import actions so each file has one atomic commit.
//! The dialog runs outside the poll and does not borrow the menu state.

use super::{State, change};
use crate::modules::gameinput::mnk;
use crate::settings::{Opt, parse, save_choices};
use larp_game::settings::Target;
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};

const MAX_BYTES: u64 = 1 << 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Action {
    Export,
    Settings,
    Controls,
}

impl Action {
    pub(super) fn words(self) -> (&'static str, &'static str) {
        match self {
            Self::Export => ("Export settings", "Save portable settings and keyboard and mouse controls in one new INI file. Local paths, device choices, shortcuts and budgets stay here."),
            Self::Settings => ("Import settings", "Choose an F10 export to apply portable settings. Fixed and unsupported choices are skipped. Import keyboard and mouse controls separately."),
            Self::Controls => ("Import controls", "Apply only the keyboard and mouse controls from an F10 export. An invalid binding cancels the entire controls import."),
        }
    }
}

// The v1 exchange is local and opt-in. New settings must be classified before
// they can cross machines, even when they have innocuous names.
const PORTABLE_KEYS: &[&str] = &[
    "display_mode", "hdr", "hdr_peak_brightness", "hdr_black_level", "hdr_brightness",
    "hdr_paper_white", "hdr_tonemap", "hdr_peak_nits", "hdr_game_nits", "hdr_black_floor",
    "hdr_highlights", "hdr_shadows", "hdr_contrast", "hdr_saturation", "hdr_vignette",
    "frame_rate", "frame_pacing", "upscaler", "upscaler_mode", "upscaler_sharpening",
    "upscaler_sharpener", "ray_reconstruction", "raw_reflections", "neural_rendering",
    "neural_rendering_scale", "neural_rendering_passes", "neural_rendering_style",
    "neural_rendering_strength", "neural_rendering_detail", "neural_rendering_local_tone",
    "neural_rendering_skin_detail", "neural_rendering_auto_mask", "neural_rendering_preset",
    "frame_generation", "frame_generator", "reflex", "antilag2", "frame_warp",
    "frame_warp_reach", "texture_detail", "dynamic_vram", "window_filter", "texture_sharpness",
    "anisotropic_filtering", "full_reflections", "depth_of_field", "first_person",
    "first_person_fov", "color_filter", "vignette", "aim_vignette", "dark_edges", "heat_haze",
    "draw_scale", "crowd_density", "traffic_density", "scaling_mode", "taa", "motion_blur",
    "motion_blur_limit", "motion_blur_scale", "gamma", "sync_interval", "dark_title",
    "hud_placement", "hud_scale", "shown_frame_cap", "background_frame_cap", "exposure",
    "sun_shadow_sharpness", "rain_fix", "perf_overlay", "panel_scale", "panel_position",
    "menu_scale", "overlay_opacity", "panel_color", "panel_small_detail", "perf_alerts",
];

fn portable(opt: &Opt) -> bool {
    let def = opt.def;
    !def.at_launch() && !def.ini_only()
        && !matches!(def.target, Target::Startup(_) | Target::PanelKey(_) | Target::ScreenshotKey)
        && !matches!(def.page, larp_game::settings::Page::Controller)
        && PORTABLE_KEYS.contains(&def.key)
        && !["path", "folder", "device", "dll", "guid", "serial", "budget"].iter().any(|w| def.key.contains(w))
        && !def.key.ends_with("_dir") && !def.key.ends_with("_id")
}

fn render(s: &State) -> String {
    let mut out = String::from("; Dekubi X F10 export. Import under Display > Share settings.\n[larp-settings]\nformat = larp-settings\nversion = 1\n\n[settings]\n");
    for opt in s.opts.iter().filter(|o| portable(o) && o.env.is_none() && o.held().is_none()) {
        let value = opt.wanted.map_or("default", |index| opt.def.choices[index].text);
        out.push_str(&format!("{} = {value}\n", opt.def.key));
    }
    let controls = mnk::export_controls();
    if !controls.is_empty() {
        out.push_str("\n[controls]\n");
        for (name, value) in controls {
            out.push_str(&format!("{name} = {value}\n"));
        }
    }
    out
}

type Updates = Vec<(String, String)>;

fn decode(text: &str, section: &str) -> Result<Updates, String> {
    if text.len() as u64 > MAX_BYTES || text.contains('\0') {
        return Err("Choose an INI file up to 1 MiB without NUL characters.".into());
    }
    let mut current = String::new();
    let mut version = None;
    let mut format = None;
    let mut values = BTreeMap::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        let line = line.split([';', '#']).next().unwrap_or_default().trim();
        if let Some(name) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            current = name.trim().to_ascii_lowercase();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        let key = key.trim().to_ascii_lowercase();
        let value = value.trim();
        if current == "larp-settings" {
            match key.as_str() {
                "version" => version = Some(value),
                "format" => format = Some(value),
                _ => {}
            }
        } else if current == section {
            if key.len() > 128 || value.len() > 256 || values.len() >= 4096 {
                return Err("An entry or section is too large.".into());
            }
            values.insert(key, value.to_owned());
        }
    }
    if version != Some("1") || !format.is_some_and(|v| v.eq_ignore_ascii_case("larp-settings")) {
        return Err("Choose a version 1 F10 export.".into());
    }
    Ok(values.into_iter().collect())
}

pub(super) fn import_settings(s: &mut State, entries: &[(String, String)]) -> Result<String, String> {
    let mut picks = Vec::new();
    let mut accepted = 0;
    for (key, value) in entries {
        let Some(index) = s.opts.iter().position(|o| o.def.key == key) else { continue };
        let opt = &s.opts[index];
        if !portable(opt) || opt.env.is_some() || opt.held().is_some() || !super::catalog::usable(opt.def.key) {
            continue;
        }
        let Some(pick) = parse(opt.def, value) else { continue };
        if pick.is_some_and(|i| change::hidden(opt.def, i)) {
            continue;
        }
        accepted += 1;
        if opt.wanted != pick {
            picks.push((index, pick));
        }
    }
    if accepted == 0 {
        return Err("No applicable settings in this file.".into());
    }
    let skipped = entries.len() - accepted;
    if !picks.is_empty() {
        let choices: Vec<_> = picks.iter().map(|&(index, pick)| {
            let def = s.opts[index].def;
            (def, pick.map_or("default", |i| def.choices[i].text))
        }).collect();
        save_choices(&s.path, &mut s.file, &choices)
            .map_err(|_| "Could not save settings.ini. No settings changed.".to_owned())?;
        for &(index, pick) in &picks {
            change::apply_saved(s, index, pick);
        }
    }
    Ok(format!("{} changed, {skipped} skipped. Restart for startup options.", picks.len()))
}

enum ResultFile {
    Cancelled,
    Exported,
    Settings(Updates),
    Controls(Updates),
}

pub(super) struct Job(Receiver<Result<ResultFile, String>>);

fn write_export(path: &Path, text: &str) -> Result<(), String> {
    let mut file = std::fs::File::create_new(path).map_err(|_| "Choose a new file in a writable folder.")?;
    let result = file.write_all(text.as_bytes()).and_then(|()| file.sync_all());
    drop(file);
    if result.is_err() {
        let _ = std::fs::remove_file(path);
        return Err("Could not finish writing the export.".into());
    }
    Ok(())
}

fn exchange(action: Action, owner: isize, folder: &Path, snapshot: Option<String>) -> Result<ResultFile, String> {
    let Some(path) = pick_file(owner, Some(folder), action == Action::Export)? else {
        return Ok(ResultFile::Cancelled);
    };
    if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("ini")) {
        return Err("Choose an INI file.".into());
    }
    if let Some(text) = snapshot {
        write_export(&path, &text)?;
        return Ok(ResultFile::Exported);
    }
    let file = std::fs::File::open(path).map_err(|_| "Could not open the selected file.")?;
    if !file.metadata().is_ok_and(|m| m.is_file() && m.len() <= MAX_BYTES) {
        return Err("Choose a regular INI file up to 1 MiB.".into());
    }
    let mut text = String::new();
    file.take(MAX_BYTES + 1).read_to_string(&mut text).map_err(|_| "Could not read the INI as UTF-8.")?;
    if action == Action::Controls {
        decode(&text, "controls").map(ResultFile::Controls)
    } else {
        decode(&text, "settings").map(ResultFile::Settings)
    }
}

pub(super) fn start(s: &mut State, action: Action) {
    if s.menu.exchange.is_some() {
        return;
    }
    let folder = s.path.parent().unwrap_or(Path::new(".")).to_owned();
    let snapshot = (action == Action::Export).then(|| render(s));
    let owner = game_window();
    let (send, recv) = std::sync::mpsc::channel();
    let worker = std::thread::Builder::new().name("f10-exchange".into()).spawn(move || {
        let _ = send.send(exchange(action, owner, &folder, snapshot));
    });
    if worker.is_ok() {
        s.menu.exchange = Some(Job(recv));
        s.menu.report(Ok(()), "Choose a file or cancel.");
    } else {
        s.menu.report(Err("Could not start the file dialog.".into()), "");
    }
}

pub(super) fn poll(s: &mut State) -> bool {
    let Some(job) = &s.menu.exchange else { return false };
    let result = match job.0.try_recv() {
        Err(TryRecvError::Empty) => return false,
        Err(TryRecvError::Disconnected) => Err("The file dialog closed unexpectedly.".into()),
        Ok(result) => result,
    };
    s.menu.exchange = None;
    let note = result.and_then(|file| match file {
        ResultFile::Cancelled => Ok("Cancelled.".into()),
        ResultFile::Exported => Ok("Export saved.".into()),
        ResultFile::Settings(entries) => import_settings(s, &entries),
        ResultFile::Controls(entries) => mnk::import_controls(&entries).map(|()| "Controls saved.".into()),
    });
    match note {
        Ok(text) => s.menu.report(Ok(()), &text),
        Err(reason) => s.menu.report(Err(reason), ""),
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v1_reads_only_the_requested_section_and_limits_input() {
        let header = "\u{feff}[larp-settings]\nformat = larp-settings\nversion = 1\n";
        let text = format!("{header}[settings]\nHDR=on\nhdr=off ; new\n[menu]\nhdr=on\n[controls]\nX=K\n");
        assert_eq!(decode(&text, "settings").unwrap(), [("hdr".into(), "off".into())]);
        assert_eq!(decode(&text, "controls").unwrap(), [("x".into(), "K".into())]);
        assert!(decode(&text.replace("= 1", "= 2"), "settings").is_err());
        assert!(decode(&text.replace("= larp-settings", "= other"), "controls").is_err());
        assert!(decode("[settings]\nhdr=on\n", "settings").is_err());
        assert!(decode(&format!("{header}{}", "x".repeat(MAX_BYTES as usize)), "settings").is_err());
        assert!(decode(&format!("{header}[settings]\nhdr=on\0off"), "settings").is_err());
    }

    #[test]
    fn portable_scope_is_known_and_leaves_machine_choices_and_shortcuts_local() {
        for key in PORTABLE_KEYS {
            assert!(larp_game::settings::SETTINGS.iter().any(|def| def.key == *key), "{key}");
        }
        assert!(PORTABLE_KEYS.contains(&"depth_of_field"));
        for key in [
            "resolution", "output_size", "f11_screenshot", "first_person_key",
            "menu_key", "panel_key", "stream_budget", "card_budget", "controller_connection",
        ] {
            assert!(!PORTABLE_KEYS.contains(&key), "{key}");
        }
    }

    #[test]
    fn export_never_replaces_an_existing_file() {
        let path = std::env::temp_dir().join(format!("larp-export-{}.ini", std::process::id()));
        write_export(&path, "original").unwrap();
        assert!(write_export(&path, "replacement").is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "original");
        std::fs::remove_file(path).unwrap();
    }
}

/// The window the dialog belongs to: the foreground window if it is ours (the
/// menu was just used in it), else none.
#[cfg(windows)]
fn game_window() -> isize {
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId,
    };
    // SAFETY: plain queries; the handle is only passed on.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return 0;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == GetCurrentProcessId() {
            hwnd as isize
        } else {
            0
        }
    }
}

#[cfg(not(windows))]
fn game_window() -> isize {
    0
}

/// The native file dialog (`IFileDialog`): the `.ini` chosen, none
/// if cancelled.
#[cfg(windows)]
fn pick_file(owner: isize, start: Option<&Path>, save: bool) -> Result<Option<PathBuf>, String> {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoTaskMemFree, CoUninitialize,
    };
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST, FileOpenDialog,
        FileSaveDialog, IFileDialog, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
    };
    use windows::core::{HRESULT, PCWSTR, w};

    const ERROR_CANCELLED: u32 = 1223;
    // SAFETY: COM on a thread of its own, initialised and uninitialised here;
    // every interface is released before `CoUninitialize`.
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if init.is_err() {
            return Err(format!("COM did not start ({init:?})"));
        }
        let result = (|| -> windows::core::Result<Option<PathBuf>> {
            let class = if save { &FileSaveDialog } else { &FileOpenDialog };
            let dialog: IFileDialog = CoCreateInstance(class, None, CLSCTX_INPROC_SERVER)?;
            let mut options = dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR;
            if save {
                dialog.SetTitle(w!("Export F10 settings to a new file"))?;
                dialog.SetFileName(w!("larp-settings-export.ini"))?;
                dialog.SetDefaultExtension(w!("ini"))?;
            } else {
                options |= FOS_FILEMUSTEXIST;
                dialog.SetTitle(w!("Import F10 settings (.ini)"))?;
            }
            dialog.SetOptions(options)?;
            let types = [
                COMDLG_FILTERSPEC {
                    pszName: w!("Settings (*.ini)"),
                    pszSpec: w!("*.ini"),
                },
                COMDLG_FILTERSPEC {
                    pszName: w!("All files"),
                    pszSpec: w!("*.*"),
                },
            ];
            dialog.SetFileTypes(&types)?;
            if let Some(start) = start {
                let wide: Vec<u16> = start
                    .as_os_str()
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();
                if let Ok(item) =
                    SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(wide.as_ptr()), None)
                {
                    let _ = dialog.SetFolder(&item);
                }
            }
            let parent = (owner != 0).then_some(HWND(owner as *mut core::ffi::c_void));
            if let Err(e) = dialog.Show(parent) {
                if e.code() == HRESULT::from_win32(ERROR_CANCELLED) {
                    return Ok(None);
                }
                return Err(e);
            }
            let item = dialog.GetResult()?;
            let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = PathBuf::from(OsString::from_wide(name.as_wide()));
            CoTaskMemFree(Some(name.0 as *const core::ffi::c_void));
            Ok(Some(path))
        })();
        CoUninitialize();
        result.map_err(|e| e.to_string())
    }
}

#[cfg(not(windows))]
fn pick_file(_owner: isize, _start: Option<&Path>, _save: bool) -> Result<Option<PathBuf>, String> {
    Err("no file dialog on this host".to_owned())
}
