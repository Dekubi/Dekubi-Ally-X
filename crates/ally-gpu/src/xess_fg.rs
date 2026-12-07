//! Intel XeSS Frame Generation (XeSS-FG) Direct3D 12 backend (`libxess_fg.dll`).
//!
//! Loaded dynamically when `DEKUBI_XESS_FG=1` is set (from `DEKUBI_XESS_DIR`,
//! `<exe_dir>\xess\libxess_fg.dll`, `<exe_dir>\libxess_fg.dll`, or
//! `%LOCALAPPDATA%\DekubiX\xess\libxess_fg.dll`).
//!
//! Matches Intel's official `inc/xess_fg/xefg_swapchain.h` and
//! `inc/xess_fg/xefg_swapchain_d3d12.h` (`pack(8)` C ABI).

use std::ffi::{CStr, c_void};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::{ID3D12CommandQueue, ID3D12Device};
use windows::Win32::Graphics::Dxgi::IDXGISwapChain3;
use windows::core::{GUID, Interface};

type XefgHandle = *mut c_void;
type XefgResult = i32;

const XEFG_RESULT_SUCCESS: XefgResult = 0;
const XEFG_UI_MODE_AUTO: u32 = 0;
const XEFG_UI_COMPOSITION_DISABLED: u32 = 0;

/// Exact `xefg_swapchain_d3d12_init_params_t` (`#pragma pack(push, 8)`).
#[repr(C)]
struct XefgD3D12InitParams {
    p_application_swap_chain: *mut c_void,
    init_flags: u32,
    max_interpolated_frames: u32,
    creation_node_mask: u32,
    visible_node_mask: u32,
    p_temp_buffer_heap: *mut c_void,
    buffer_heap_offset: u64,
    p_temp_texture_heap: *mut c_void,
    texture_heap_offset: u64,
    p_pipeline_library: *mut c_void,
    ui_mode: u32,
}

type FnCreateContext = unsafe extern "C" fn(*mut c_void, *mut XefgHandle) -> XefgResult;
type FnInitFromSwapChain =
    unsafe extern "C" fn(XefgHandle, *mut c_void, *const XefgD3D12InitParams) -> XefgResult;
type FnGetSwapChainPtr =
    unsafe extern "C" fn(XefgHandle, *const GUID, *mut *mut c_void) -> XefgResult;
type FnSetEnabled = unsafe extern "C" fn(XefgHandle, u32) -> XefgResult;
type FnSetNumInterpolated = unsafe extern "C" fn(XefgHandle, u32) -> XefgResult;
type FnSetPresentId = unsafe extern "C" fn(XefgHandle, u32) -> XefgResult;
type FnSetUiState = unsafe extern "C" fn(XefgHandle, u32) -> XefgResult;
type FnDestroy = unsafe extern "C" fn(XefgHandle) -> XefgResult;

struct Api {
    create_context: FnCreateContext,
    init_from_swap_chain: FnInitFromSwapChain,
    get_swap_chain_ptr: FnGetSwapChainPtr,
    set_enabled: FnSetEnabled,
    set_num_interpolated: Option<FnSetNumInterpolated>,
    set_present_id: Option<FnSetPresentId>,
    set_ui_state: Option<FnSetUiState>,
    destroy: FnDestroy,
}

struct Live {
    handle: XefgHandle,
    enabled: bool,
}

// SAFETY: XeSS-FG context handle is synchronized behind LIVE mutex.
unsafe impl Send for Live {}

static API: OnceLock<Option<Api>> = OnceLock::new();
static LIVE: Mutex<Option<Live>> = Mutex::new(None);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static FALLBACK_ANR: AtomicBool = AtomicBool::new(false);

/// Whether Intel XeSS-FG was requested (`DEKUBI_XESS_FG=1`), returning the
/// requested total frame multiplier (`2..=4`).
pub fn active_config() -> Option<u32> {
    static CFG: OnceLock<Option<u32>> = OnceLock::new();
    *CFG.get_or_init(|| {
        let on = std::env::var("DEKUBI_XESS_FG")
            .ok()
            .is_some_and(|v| matches!(v.trim(), "1" | "true" | "on" | "yes"));
        if !on {
            return None;
        }
        let mult = std::env::var("DEKUBI_XESS_FG_X")
            .ok()
            .and_then(|v| v.trim().parse::<u32>().ok())
            .map(|n| n.clamp(2, 4))
            .unwrap_or(2);
        Some(mult)
    })
}

/// True if XeSS-FG was requested but `libxess_fg.dll` could not initialize,
/// allowing the presenter to fall back cleanly to native D3D12 `ANR-FG`.
pub fn fell_back_to_anr() -> bool {
    FALLBACK_ANR.load(Ordering::Relaxed)
}

/// Whether Intel XeSS-FG is actively wrapping the swap chain.
pub fn is_active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

fn find_dll() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("DEKUBI_XESS_DIR").filter(|v| !v.is_empty()) {
        let p = PathBuf::from(dir).join("libxess_fg.dll");
        if p.is_file() {
            return Some(p);
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        for rel in ["xess\\libxess_fg.dll", "libxess_fg.dll"] {
            let p = dir.join(rel);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let p = PathBuf::from(local)
            .join("DekubiX")
            .join("xess")
            .join("libxess_fg.dll");
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn load_api() -> Option<&'static Api> {
    API.get_or_init(|| {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::System::LibraryLoader::{
            GetProcAddress, LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW,
        };

        let Some(path) = find_dll() else {
            tracing::warn!(
                "XeSS-FG: libxess_fg.dll not found (place in xess\\libxess_fg.dll beside Dekubi X.exe); falling back to native D3D12 ANR-FG"
            );
            return None;
        };
        let wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: NUL-terminated path to an existing DLL.
        let module = unsafe {
            LoadLibraryExW(
                wide.as_ptr(),
                std::ptr::null_mut(),
                LOAD_WITH_ALTERED_SEARCH_PATH,
            )
        };
        if module.is_null() {
            let err = std::io::Error::last_os_error();
            tracing::warn!(path = %path.display(), %err, "XeSS-FG: failed to load libxess_fg.dll; falling back to native D3D12 ANR-FG");
            return None;
        }
        let proc = |name: &CStr| -> Option<*const c_void> {
            // SAFETY: module is loaded and name is NUL-terminated.
            let p = unsafe { GetProcAddress(module, name.as_ptr().cast()) }?;
            Some(p as *const c_void)
        };
        // SAFETY: every symbol signature matches Intel's xefg_swapchain_d3d12.h.
        unsafe {
            let create_context: FnCreateContext =
                std::mem::transmute(proc(c"xefgSwapChainD3D12CreateContext")?);
            let init_from_swap_chain: FnInitFromSwapChain =
                std::mem::transmute(proc(c"xefgSwapChainD3D12InitFromSwapChain")?);
            let get_swap_chain_ptr: FnGetSwapChainPtr =
                std::mem::transmute(proc(c"xefgSwapChainD3D12GetSwapChainPtr")?);
            let set_enabled: FnSetEnabled =
                std::mem::transmute(proc(c"xefgSwapChainSetEnabled")?);
            let destroy: FnDestroy = std::mem::transmute(proc(c"xefgSwapChainDestroy")?);
            let set_num_interpolated = proc(c"xefgSwapChainSetNumInterpolatedFrames")
                .map(|p| std::mem::transmute::<*const c_void, FnSetNumInterpolated>(p));
            let set_present_id = proc(c"xefgSwapChainSetPresentId")
                .map(|p| std::mem::transmute::<*const c_void, FnSetPresentId>(p));
            let set_ui_state = proc(c"xefgSwapChainSetUiCompositionState")
                .map(|p| std::mem::transmute::<*const c_void, FnSetUiState>(p));
            tracing::info!(path = %path.display(), "XeSS-FG: loaded libxess_fg.dll");
            Some(Api {
                create_context,
                init_from_swap_chain,
                get_swap_chain_ptr,
                set_enabled,
                set_num_interpolated,
                set_present_id,
                set_ui_state,
                destroy,
            })
        }
    })
    .as_ref()
}

/// Wraps `swap_chain` with Intel's XeSS-FG proxy swap chain when `DEKUBI_XESS_FG=1`.
/// On failure (missing DLL or unsupported hardware), returns the original `swap_chain`
/// unchanged and flags [`fell_back_to_anr`] so native D3D12 `ANR-FG` takes over.
pub(crate) fn wrap_swap_chain(
    device: &ID3D12Device,
    queue: &ID3D12CommandQueue,
    swap_chain: IDXGISwapChain3,
    multiplier: u32,
) -> IDXGISwapChain3 {
    let Some(api) = load_api() else {
        FALLBACK_ANR.store(true, Ordering::Relaxed);
        return swap_chain;
    };
    // Swap chain re-created: the old context goes with its old proxy.
    if let Some(old) = LIVE.lock().unwrap_or_else(|e| e.into_inner()).take() {
        ACTIVE.store(false, Ordering::Relaxed);
        // SAFETY: the old context's proxy swap chain is being replaced.
        unsafe {
            (api.destroy)(old.handle);
        }
    }
    let mut handle: XefgHandle = std::ptr::null_mut();
    // SAFETY: valid D3D12 device pointer.
    let rc = unsafe { (api.create_context)(device.as_raw(), &mut handle) };
    if rc != XEFG_RESULT_SUCCESS || handle.is_null() {
        tracing::warn!(
            rc,
            "XeSS-FG: xefgSwapChainD3D12CreateContext failed; falling back to native D3D12 ANR-FG"
        );
        FALLBACK_ANR.store(true, Ordering::Relaxed);
        return swap_chain;
    }
    let interp = multiplier.saturating_sub(1).clamp(1, 3);
    let params = XefgD3D12InitParams {
        p_application_swap_chain: swap_chain.as_raw(),
        init_flags: 0,
        max_interpolated_frames: interp,
        creation_node_mask: 0,
        visible_node_mask: 0,
        p_temp_buffer_heap: std::ptr::null_mut(),
        buffer_heap_offset: 0,
        p_temp_texture_heap: std::ptr::null_mut(),
        texture_heap_offset: 0,
        p_pipeline_library: std::ptr::null_mut(),
        ui_mode: XEFG_UI_MODE_AUTO,
    };
    // SAFETY: valid handle, queue, and init params matching Intel's pack(8) ABI.
    let rc = unsafe { (api.init_from_swap_chain)(handle, queue.as_raw(), &params) };
    if rc != XEFG_RESULT_SUCCESS {
        tracing::warn!(
            rc,
            "XeSS-FG: xefgSwapChainD3D12InitFromSwapChain failed; falling back to native D3D12 ANR-FG"
        );
        unsafe {
            (api.destroy)(handle);
        }
        FALLBACK_ANR.store(true, Ordering::Relaxed);
        return swap_chain;
    }
    let mut proxy_raw: *mut c_void = std::ptr::null_mut();
    let iid = IDXGISwapChain3::IID;
    // SAFETY: queries IDXGISwapChain3 interface on the XeSS-FG proxy swap chain.
    let rc = unsafe { (api.get_swap_chain_ptr)(handle, &iid, &mut proxy_raw) };
    if rc != XEFG_RESULT_SUCCESS || proxy_raw.is_null() {
        tracing::warn!(
            rc,
            "XeSS-FG: xefgSwapChainD3D12GetSwapChainPtr failed; falling back to native D3D12 ANR-FG"
        );
        unsafe {
            (api.destroy)(handle);
        }
        FALLBACK_ANR.store(true, Ordering::Relaxed);
        return swap_chain;
    }
    // SAFETY: GetSwapChainPtr returns an AddRef'd IDXGISwapChain3 pointer.
    let proxy = unsafe { IDXGISwapChain3::from_raw(proxy_raw) };
    unsafe {
        if let Some(f) = api.set_ui_state {
            let _ = f(handle, XEFG_UI_COMPOSITION_DISABLED);
        }
        if let Some(f) = api.set_num_interpolated {
            let _ = f(handle, interp);
        }
        let _ = (api.set_enabled)(handle, 1);
    }
    *LIVE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Live {
        handle,
        enabled: true,
    });
    ACTIVE.store(true, Ordering::Relaxed);
    FALLBACK_ANR.store(false, Ordering::Relaxed);
    tracing::info!(
        multiplier,
        interpolated_frames = interp,
        "XeSS-FG: Intel proxy swap chain active"
    );
    proxy
}

/// Updates Intel XeSS-FG enabled state and present ID ahead of `Present()`.
pub(crate) fn before_present(frame: u64, pause: bool) {
    if !ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    let Some(api) = API.get().and_then(|a| a.as_ref()) else {
        return;
    };
    let mut guard = LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(live) = guard.as_mut() else {
        return;
    };
    let want = !pause;
    if live.enabled != want {
        // SAFETY: valid handle under LIVE lock.
        unsafe {
            let _ = (api.set_enabled)(live.handle, u32::from(want));
        }
        live.enabled = want;
    }
    if let Some(f) = api.set_present_id {
        // SAFETY: valid handle under LIVE lock.
        unsafe {
            let _ = f(live.handle, frame as u32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_params_layout_matches_intel_pack8_abi() {
        assert_eq!(std::mem::size_of::<XefgD3D12InitParams>(), 72);
    }
}
