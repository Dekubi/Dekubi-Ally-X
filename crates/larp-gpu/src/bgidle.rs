//! `LARP_D3D_BG_IDLE` (on by default when `SetBackgroundProcessingMode` was
//! refused, `crate::background`; `=0` off, `=1` always on, `=driver` also
//! lowers unnamed threads started in driver shader compilers): lowers D3D12
//! background shader compilation threads to `THREAD_PRIORITY_IDLE` so they
//! only run on idle cores.
//!
//! Ported from DropItLikeItsHot 1.4 (GPL-3.0-or-later).

use std::collections::HashSet;
use std::ffi::{OsStr, c_void};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, LocalFree};
use windows_sys::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleFileNameW, GetModuleHandleExW,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcessId, GetCurrentThreadId, GetThreadDescription, GetThreadPriority, OpenThread,
    SetThreadPriority, THREAD_PRIORITY_IDLE, THREAD_QUERY_INFORMATION,
    THREAD_QUERY_LIMITED_INFORMATION, THREAD_SET_LIMITED_INFORMATION,
};

/// Seconds after device creation at which threads are scanned.
const PASSES_S: [u64; 15] = [0, 2, 5, 10, 20, 30, 45, 60, 90, 120, 180, 240, 300, 420, 600];

/// Driver shader-compiler modules whose unnamed threads `=driver` lowers too.
const COMPILERS: &[&str] = &["nvgpucomp64.dll"];

const TH32CS_SNAPTHREAD: u32 = 0x0000_0004;
const THREAD_QUERY_SET_WIN32_START_ADDRESS: u32 = 9;

#[repr(C)]
struct ThreadEntry32 {
    dw_size: u32,
    cnt_usage: u32,
    th32_thread_id: u32,
    th32_owner_process_id: u32,
    tp_base_pri: i32,
    tp_delta_pri: i32,
    dw_flags: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateToolhelp32Snapshot(dw_flags: u32, th32_process_id: u32) -> HANDLE;
    fn Thread32First(h_snapshot: HANDLE, lpte: *mut ThreadEntry32) -> i32;
    fn Thread32Next(h_snapshot: HANDLE, lpte: *mut ThreadEntry32) -> i32;
}

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQueryInformationThread(
        thread_handle: HANDLE,
        thread_information_class: u32,
        thread_information: *mut c_void,
        thread_information_length: u32,
        return_length: *mut u32,
    ) -> i32;
}

/// What is lowered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wanted {
    Off,
    /// Threads named as the runtime's background threads.
    Named,
    /// Named threads plus unnamed threads begun in a driver compiler ([`COMPILERS`]).
    NamedAndCompiler,
}

fn value_is_off(value: &OsStr) -> bool {
    let s = value.to_string_lossy();
    let t = s.trim();
    t.is_empty()
        || t == "0"
        || t.eq_ignore_ascii_case("off")
        || t.eq_ignore_ascii_case("false")
        || t.eq_ignore_ascii_case("no")
}

/// What `LARP_D3D_BG_IDLE` (`value`, `None` unset) asks for when background
/// work `still_runs` (the D3D12 call was refused or missing).
pub(crate) fn wanted(still_runs: bool, value: Option<&OsStr>) -> Wanted {
    let Some(value) = value else {
        return if still_runs {
            Wanted::Named
        } else {
            Wanted::Off
        };
    };
    if value.to_string_lossy().trim().eq_ignore_ascii_case("driver") {
        return Wanted::NamedAndCompiler;
    }
    if value_is_off(value) {
        Wanted::Off
    } else {
        Wanted::Named
    }
}

/// Whether a thread description names a D3D background thread (and not one of ours).
pub(crate) fn is_background_name(name: &str) -> bool {
    let name = name.trim().to_ascii_lowercase();
    !name.starts_with("larp") && name.contains("d3d") && name.contains("background")
}

/// Whether `module` (a path or file name) is one of [`COMPILERS`].
pub(crate) fn is_compiler_module(module: &str) -> bool {
    let file = module.rsplit(['\\', '/']).next().unwrap_or(module);
    COMPILERS.iter().any(|c| file.eq_ignore_ascii_case(c))
}

/// Starts the background scanner thread if [`wanted`]; called after device creation.
pub(crate) fn start(still_runs: bool) {
    let wanted = wanted(still_runs, std::env::var_os("LARP_D3D_BG_IDLE").as_deref());
    if wanted == Wanted::Off {
        if still_runs {
            tracing::info!(
                "LARP_D3D_BG_IDLE=0: the driver's background compile threads keep their priority"
            );
        }
        return;
    }
    tracing::info!(
        ?wanted,
        "LARP_D3D_BG_IDLE: lowering D3D background compile threads to idle priority (LARP_D3D_BG_IDLE=0 disables)"
    );
    if let Err(e) = std::thread::Builder::new()
        .name("larp-d3d-bg-idle".into())
        .spawn(move || run(wanted))
    {
        tracing::warn!("LARP_D3D_BG_IDLE: failed to start scanner thread: {e}");
    }
}

fn run(wanted: Wanted) {
    let began = Instant::now();
    let mut seen: HashSet<u32> = HashSet::new();
    let mut total = 0usize;
    for (n, at) in PASSES_S.iter().enumerate() {
        std::thread::sleep(Duration::from_secs(*at).saturating_sub(began.elapsed()));
        let pass = pass(wanted);
        let new = pass.threads.iter().filter(|t| seen.insert(t.0)).count();
        total += new;
        if n == 0 || n == PASSES_S.len() - 1 || new > 0 || pass.lowered > 0 || pass.failed > 0 {
            tracing::info!(
                after_s = at,
                found = pass.threads.len(),
                new,
                lowered = pass.lowered,
                already_idle = pass.already,
                failed = pass.failed,
                unnamed_compiler_threads_left = pass.compiler_left,
                threads = %pass.summary(),
                "LARP_D3D_BG_IDLE: D3D background compile threads at idle priority"
            );
        }
    }
    tracing::info!(threads_seen = total, "LARP_D3D_BG_IDLE: last pass done");
}

#[derive(Default)]
struct Pass {
    threads: Vec<(u32, String, String)>,
    lowered: usize,
    already: usize,
    failed: usize,
    compiler_left: usize,
}

impl Pass {
    fn summary(&self) -> String {
        let mut groups: Vec<(String, usize)> = Vec::new();
        for (_, name, module) in &self.threads {
            let key = format!("{name} ({module})");
            match groups.iter_mut().find(|g| g.0 == key) {
                Some(g) => g.1 += 1,
                None => groups.push((key, 1)),
            }
        }
        if groups.is_empty() {
            return "none".to_owned();
        }
        groups
            .iter()
            .map(|(k, n)| format!("{k} x{n}"))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

fn process_thread_ids() -> Vec<u32> {
    // SAFETY: plain queries on current process / toolhelp snapshot.
    let pid = unsafe { GetCurrentProcessId() };
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snap.is_null() || snap == INVALID_HANDLE_VALUE {
        return Vec::new();
    }
    let mut ids = Vec::new();
    let mut entry = ThreadEntry32 {
        dw_size: size_of::<ThreadEntry32>() as u32,
        cnt_usage: 0,
        th32_thread_id: 0,
        th32_owner_process_id: 0,
        tp_base_pri: 0,
        tp_delta_pri: 0,
        dw_flags: 0,
    };
    // SAFETY: entry.dw_size is initialized; snap is a valid snapshot handle.
    if unsafe { Thread32First(snap, &mut entry) } != 0 {
        loop {
            if entry.th32_owner_process_id == pid {
                ids.push(entry.th32_thread_id);
            }
            entry.dw_size = size_of::<ThreadEntry32>() as u32;
            if unsafe { Thread32Next(snap, &mut entry) } == 0 {
                break;
            }
        }
    }
    // SAFETY: snap was opened above.
    unsafe { CloseHandle(snap) };
    ids
}

fn thread_name(handle: HANDLE) -> String {
    let mut ptr: *mut u16 = std::ptr::null_mut();
    // SAFETY: valid thread handle with query rights; LocalFree frees ptr on success.
    let hr = unsafe { GetThreadDescription(handle, &mut ptr) };
    if hr < 0 || ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    // SAFETY: ptr is NUL-terminated UTF-16 returned by GetThreadDescription.
    unsafe {
        while len < 256 && *ptr.add(len) != 0 {
            len += 1;
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
        LocalFree(ptr.cast());
        s
    }
}

fn pass(wanted: Wanted) -> Pass {
    // SAFETY: plain query.
    let me = unsafe { GetCurrentThreadId() };
    let mut pass = Pass::default();
    for id in process_thread_ids() {
        if id == me {
            continue;
        }
        // SAFETY: thread in this process; closed below.
        let handle = unsafe {
            OpenThread(
                THREAD_QUERY_INFORMATION
                    | THREAD_QUERY_LIMITED_INFORMATION
                    | THREAD_SET_LIMITED_INFORMATION,
                0,
                id,
            )
        };
        if handle.is_null() {
            continue;
        }
        let name = thread_name(handle);
        let hit = if is_background_name(&name) {
            Some(name)
        } else if name.is_empty() {
            let module = start_module(handle);
            if module.as_deref().is_some_and(is_compiler_module) {
                if wanted == Wanted::NamedAndCompiler {
                    Some("unnamed".to_owned())
                } else {
                    pass.compiler_left += 1;
                    None
                }
            } else {
                None
            }
        } else {
            None
        };
        if let Some(name) = hit {
            let module =
                start_module(handle).map_or_else(|| "?".to_owned(), |m| file_name(&m).to_owned());
            lower(handle, &mut pass);
            pass.threads.push((id, name, module));
        }
        // SAFETY: opened above.
        unsafe { CloseHandle(handle) };
    }
    pass
}

fn lower(handle: HANDLE, pass: &mut Pass) {
    // SAFETY: open handle with query and set rights.
    let now = unsafe { GetThreadPriority(handle) };
    if now == THREAD_PRIORITY_IDLE {
        pass.already += 1;
    } else if unsafe { SetThreadPriority(handle, THREAD_PRIORITY_IDLE) } != 0 {
        pass.lowered += 1;
    } else {
        pass.failed += 1;
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

fn start_module(handle: HANDLE) -> Option<String> {
    let mut start = 0usize;
    // SAFETY: pointer-sized out value for ThreadQuerySetWin32StartAddress.
    let status = unsafe {
        NtQueryInformationThread(
            handle,
            THREAD_QUERY_SET_WIN32_START_ADDRESS,
            (&raw mut start).cast(),
            size_of::<usize>() as u32,
            std::ptr::null_mut(),
        )
    };
    if status < 0 || start == 0 {
        return None;
    }
    let mut module = std::ptr::null_mut();
    // SAFETY: address lookup with unchanged refcount.
    let found = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            start as *const u16,
            &mut module,
        )
    };
    if found == 0 || module.is_null() {
        return None;
    }
    let mut path = [0u16; 520];
    // SAFETY: buffer of length `path.len()`.
    let n = unsafe { GetModuleFileNameW(module, path.as_mut_ptr(), path.len() as u32) } as usize;
    (n > 0).then(|| String::from_utf16_lossy(&path[..n.min(path.len())]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_names() {
        for name in [
            "D3D Background Thread",
            "D3D12 Background Thread",
            "d3d background",
            " D3D Background Thread 3 ",
        ] {
            assert!(is_background_name(name), "{name:?}");
        }
        for name in [
            "",
            "D3D12 Present",
            "Background",
            "larp-d3d-background",
            "larp-pipelines-3",
            "NV Background Worker",
            "DXGI Watchdog",
        ] {
            assert!(!is_background_name(name), "{name:?}");
        }
    }

    #[test]
    fn compiler_modules() {
        assert!(is_compiler_module(
            r"C:\Windows\System32\DriverStore\FileRepository\nv_dispi.inf_amd64_x\nvgpucomp64.dll"
        ));
        assert!(is_compiler_module("NVGPUCOMP64.DLL"));
        assert!(!is_compiler_module(r"C:\Windows\System32\d3d12core.dll"));
        assert!(!is_compiler_module("nvwgf2umx.dll"));
        assert!(!is_compiler_module("x-nvgpucomp64.dll"));
    }

    #[test]
    fn on_by_default_only_when_the_runtime_refused() {
        let v = |s: &str| Some(OsStr::new(s).to_owned());
        assert_eq!(wanted(true, None), Wanted::Named);
        assert_eq!(wanted(false, None), Wanted::Off);
        for off in ["0", "off", "", " 0 "] {
            assert_eq!(wanted(true, v(off).as_deref()), Wanted::Off, "{off:?}");
        }
        assert_eq!(wanted(false, v("1").as_deref()), Wanted::Named);
        assert_eq!(wanted(true, v("1").as_deref()), Wanted::Named);
        assert_eq!(
            wanted(false, v("driver").as_deref()),
            Wanted::NamedAndCompiler
        );
        assert_eq!(
            wanted(true, v(" Driver ").as_deref()),
            Wanted::NamedAndCompiler
        );
    }

    #[test]
    fn summary_groups_by_name_and_module() {
        let mut pass = Pass::default();
        assert_eq!(pass.summary(), "none");
        for id in 0..3 {
            pass.threads.push((
                id,
                "D3D Background Thread".into(),
                "d3d12core.dll".into(),
            ));
        }
        pass.threads
            .push((9, "unnamed".into(), "nvgpucomp64.dll".into()));
        assert_eq!(
            pass.summary(),
            "D3D Background Thread (d3d12core.dll) x3, unnamed (nvgpucomp64.dll) x1"
        );
    }

    #[test]
    fn a_pass_here_never_touches_our_own_threads() {
        let pass = pass(Wanted::NamedAndCompiler);
        assert!(pass.threads.iter().all(|t| !t.1.starts_with("larp")));
    }
}
