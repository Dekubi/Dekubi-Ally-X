//! Intel XeSS DX12 temporal upscaler in place of the title's FidelityFX
//! upscaler (`crate::dlss::XESS`, choice 5).
//!
//! Dynamically loads `libxess.dll` (next to the executable, in `xess/`, or on
//! PATH) and translates the title's FidelityFX upscale create/dispatch
//! descriptions into `xessD3D12CreateContext` / `xessD3D12Init` /
//! `xessD3D12Execute`. Runs on NVIDIA, AMD, and Intel SM 6.4+ GPUs.

use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};

use windows::core::Interface;

use crate::ffx::{self, Header};
use crate::object::This;

const XESS_RESULT_SUCCESS: i32 = 0;

const XESS_QUALITY_ULTRA_PERFORMANCE: i32 = 100;
const XESS_QUALITY_PERFORMANCE: i32 = 101;
const XESS_QUALITY_BALANCED: i32 = 102;
const XESS_QUALITY_QUALITY: i32 = 103;
const XESS_QUALITY_ULTRA_QUALITY: i32 = 104;
const XESS_QUALITY_AA: i32 = 106;

const XESS_INIT_FLAG_HIGH_RES_MV: u32 = 1 << 0;
const XESS_INIT_FLAG_INVERTED_DEPTH: u32 = 1 << 1;
const XESS_INIT_FLAG_JITTERED_MV: u32 = 1 << 7;
const XESS_INIT_FLAG_ENABLE_AUTOEXPOSURE: u32 = 1 << 8;

/// `FFX_UPSCALE_ENABLE_*` create flags from the title's description.
const DISPLAY_RESOLUTION_MV: u32 = 1 << 1;
const MV_JITTERED: u32 = 1 << 2;
const DEPTH_INVERTED: u32 = 1 << 3;

const OUTPUT: usize = 6;
const REQUIRED: [usize; 3] = [0, 1, 2];

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct XessVersion {
    major: u16,
    minor: u16,
    patch: u16,
    reserved: u16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Xess2d {
    x: u32,
    y: u32,
}

#[repr(C)]
struct XessD3D12InitParams {
    output_resolution: Xess2d,
    quality_setting: i32,
    init_flags: u32,
    creation_node_mask: u32,
    visible_node_mask: u32,
    temp_buffer_heap: *mut c_void,
    buffer_heap_offset: u64,
    temp_texture_heap: *mut c_void,
    texture_heap_offset: u64,
    pipeline_library: *mut c_void,
}

#[repr(C)]
struct XessD3D12ExecuteParams {
    color_texture: *mut c_void,
    velocity_texture: *mut c_void,
    depth_texture: *mut c_void,
    exposure_scale_texture: *mut c_void,
    responsive_pixel_mask_texture: *mut c_void,
    output_texture: *mut c_void,
    jitter_offset_x: f32,
    jitter_offset_y: f32,
    exposure_scale: f32,
    reset_history: u32,
    input_width: u32,
    input_height: u32,
    input_color_base: Xess2d,
    input_motion_vector_base: Xess2d,
    input_depth_base: Xess2d,
    input_responsive_mask_base: Xess2d,
    reserved0: Xess2d,
    output_color_base: Xess2d,
    descriptor_heap: *mut c_void,
    descriptor_heap_offset: u32,
}

/// Mirror of `ffxCreateContextDescUpscale` (same layout as `crate::fsr`).
#[repr(C)]
#[derive(Clone, Copy)]
struct CreateUpscale {
    header: Header,
    flags: u32,
    max_render: [u32; 2],
    max_upscale: [u32; 2],
    _message: *mut c_void,
}

/// Mirror of `ffxDispatchDescUpscale` (same layout as `crate::fsr`).
#[repr(C)]
#[derive(Clone, Copy)]
struct DispatchUpscale {
    header: Header,
    command_list: *mut c_void,
    resources: [ffx::Resource; 7],
    jitter: [f32; 2],
    vectors_scale: [f32; 2],
    render: [u32; 2],
    upscale: [u32; 2],
    sharpen: u8,
    sharpness: f32,
    frame_ms: f32,
    pre_exposure: f32,
    reset: u8,
    planes: [f32; 2],
    fov: f32,
    meters: f32,
    flags: u32,
}

type FnGetVersion = unsafe extern "C" fn(*mut XessVersion) -> i32;
type FnCreateContext = unsafe extern "C" fn(*mut c_void, *mut *mut c_void) -> i32;
type FnInit = unsafe extern "C" fn(*mut c_void, *const XessD3D12InitParams) -> i32;
type FnSetVelocityScale = unsafe extern "C" fn(*mut c_void, f32, f32) -> i32;
type FnExecute = unsafe extern "C" fn(*mut c_void, *mut c_void, *const XessD3D12ExecuteParams) -> i32;
type FnDestroyContext = unsafe extern "C" fn(*mut c_void) -> i32;

struct Api {
    _module: isize,
    version: String,
    create_context: FnCreateContext,
    init: FnInit,
    set_velocity_scale: Option<FnSetVelocityScale>,
    execute: FnExecute,
    destroy_context: FnDestroyContext,
}

// SAFETY: `libxess.dll` function pointers live for the process.
unsafe impl Send for Api {}
unsafe impl Sync for Api {}

static API: OnceLock<Result<Api, String>> = OnceLock::new();
static EVALUATED: AtomicU64 = AtomicU64::new(0);
static SKIPPED: AtomicU64 = AtomicU64::new(0);

fn candidate_paths() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        out.push(dir.join("libxess.dll"));
        out.push(dir.join("xess").join("libxess.dll"));
    }
    out.push(PathBuf::from("libxess.dll"));
    out
}

unsafe fn load_sym<T>(module: windows_sys::Win32::Foundation::HMODULE, name: &[u8]) -> Option<T> {
    use windows_sys::Win32::System::LibraryLoader::GetProcAddress;
    // SAFETY: `module` is a live HMODULE and `name` is NUL-terminated.
    let ptr = unsafe { GetProcAddress(module, name.as_ptr()) }?;
    // SAFETY: caller matches the C ABI signature of the exported symbol.
    Some(unsafe { std::mem::transmute_copy(&ptr) })
}

fn load_api() -> Result<Api, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;

    let mut module = std::ptr::null_mut();
    let mut loaded_from = PathBuf::new();
    for path in candidate_paths() {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: NUL-terminated UTF-16 path.
        let h = unsafe { LoadLibraryW(wide.as_ptr()) };
        if !h.is_null() {
            module = h;
            loaded_from = path;
            break;
        }
    }
    if module.is_null() {
        return Err("libxess.dll not found beside the executable".to_owned());
    }
    // SAFETY: `module` is a valid loaded DLL handle.
    let (get_version, create_context, init, set_velocity_scale, execute, destroy_context) = unsafe {
        (
            load_sym::<FnGetVersion>(module, b"xessGetVersion\0"),
            load_sym::<FnCreateContext>(module, b"xessD3D12CreateContext\0"),
            load_sym::<FnInit>(module, b"xessD3D12Init\0"),
            load_sym::<FnSetVelocityScale>(module, b"xessSetVelocityScale\0"),
            load_sym::<FnExecute>(module, b"xessD3D12Execute\0"),
            load_sym::<FnDestroyContext>(module, b"xessDestroyContext\0"),
        )
    };
    let (Some(create_context), Some(init), Some(execute), Some(destroy_context)) =
        (create_context, init, execute, destroy_context)
    else {
        return Err(format!(
            "{} is missing required XeSS D3D12 exports",
            loaded_from.display()
        ));
    };
    let mut ver = XessVersion::default();
    let version = if let Some(gv) = get_version
        && unsafe { gv(&mut ver) } == XESS_RESULT_SUCCESS
    {
        format!("{}.{}.{}", ver.major, ver.minor, ver.patch)
    } else {
        "2.x".to_owned()
    };
    tracing::info!(
        version = %version,
        path = %loaded_from.display(),
        "upscaler (XeSS): loaded libxess.dll"
    );
    Ok(Api {
        _module: module as isize,
        version,
        create_context,
        init,
        set_velocity_scale,
        execute,
        destroy_context,
    })
}

/// Probes `libxess.dll` once and returns its version string on success.
pub fn prepare() -> Result<String, String> {
    API.get_or_init(load_api)
        .as_ref()
        .map(|a| a.version.clone())
        .map_err(Clone::clone)
}

/// Whether `libxess.dll` loaded cleanly and can answer upscaler requests.
pub fn ready() -> bool {
    API.get().is_some_and(Result::is_ok)
}

/// Loaded XeSS version string, if ready.
pub fn version() -> Option<String> {
    API.get().and_then(|r| r.as_ref().ok()).map(|a| a.version.clone())
}

fn quality_for(render: [u32; 2], upscale: [u32; 2]) -> i32 {
    if upscale[0] == 0 {
        return XESS_QUALITY_QUALITY;
    }
    let ratio = render[0] as f32 / upscale[0] as f32;
    if ratio >= 0.95 {
        XESS_QUALITY_AA
    } else if ratio >= 0.72 {
        XESS_QUALITY_ULTRA_QUALITY
    } else if ratio >= 0.63 {
        XESS_QUALITY_QUALITY
    } else if ratio >= 0.55 {
        XESS_QUALITY_BALANCED
    } else if ratio >= 0.45 {
        XESS_QUALITY_PERFORMANCE
    } else {
        XESS_QUALITY_ULTRA_PERFORMANCE
    }
}

fn init_flags_for(ctx_flags: u32) -> u32 {
    let mut flags = XESS_INIT_FLAG_ENABLE_AUTOEXPOSURE;
    if ctx_flags & DISPLAY_RESOLUTION_MV != 0 {
        flags |= XESS_INIT_FLAG_HIGH_RES_MV;
    }
    if ctx_flags & DEPTH_INVERTED != 0 {
        flags |= XESS_INIT_FLAG_INVERTED_DEPTH;
    }
    if ctx_flags & MV_JITTERED != 0 {
        flags |= XESS_INIT_FLAG_JITTERED_MV;
    }
    flags
}

struct Runtime {
    handle: Mutex<*mut c_void>,
    output: [u32; 2],
    quality: i32,
    init_flags: u32,
}

// SAFETY: XeSS context handle is serialized by `Mutex` and destroyed on Drop.
unsafe impl Send for Runtime {}
unsafe impl Sync for Runtime {}

impl Drop for Runtime {
    fn drop(&mut self) {
        let h = *self.handle.get_mut().unwrap_or_else(|e| e.into_inner());
        if !h.is_null()
            && let Some(Ok(api)) = API.get()
        {
            // SAFETY: valid XeSS context handle no longer in use on any command list.
            unsafe { (api.destroy_context)(h) };
        }
    }
}

pub(crate) struct Context {
    runtime: Option<Arc<Runtime>>,
    flags: u32,
}

pub(crate) fn create(desc: *const u8) -> (Context, u32) {
    let Some(Ok(api)) = API.get() else {
        return (
            Context {
                runtime: None,
                flags: 0,
            },
            ffx::ERROR,
        );
    };
    // SAFETY: `desc` is the title's `ffxCreateContextDescUpscale`.
    let c = unsafe { desc.cast::<CreateUpscale>().read_unaligned() };
    let Some(host) = crate::host::host() else {
        return (
            Context {
                runtime: None,
                flags: c.flags,
            },
            ffx::ERROR,
        );
    };
    let mut handle: *mut c_void = std::ptr::null_mut();
    // SAFETY: live D3D12 device and out handle pointer.
    let rc = unsafe { (api.create_context)(host.device.as_raw(), &mut handle) };
    if rc != XESS_RESULT_SUCCESS || handle.is_null() {
        tracing::warn!(rc, "upscaler (XeSS): xessD3D12CreateContext failed");
        return (
            Context {
                runtime: None,
                flags: c.flags,
            },
            ffx::ERROR,
        );
    }
    let quality = quality_for(c.max_render, c.max_upscale);
    let init_flags = init_flags_for(c.flags);
    let params = XessD3D12InitParams {
        output_resolution: Xess2d {
            x: c.max_upscale[0],
            y: c.max_upscale[1],
        },
        quality_setting: quality,
        init_flags,
        creation_node_mask: 0,
        visible_node_mask: 0,
        temp_buffer_heap: std::ptr::null_mut(),
        buffer_heap_offset: 0,
        temp_texture_heap: std::ptr::null_mut(),
        texture_heap_offset: 0,
        pipeline_library: std::ptr::null_mut(),
    };
    // SAFETY: initialized context and valid init params.
    let rc = unsafe { (api.init)(handle, &params) };
    if rc != XESS_RESULT_SUCCESS {
        tracing::warn!(
            rc,
            output = ?c.max_upscale,
            quality,
            init_flags,
            "upscaler (XeSS): xessD3D12Init failed"
        );
        unsafe { (api.destroy_context)(handle) };
        return (
            Context {
                runtime: None,
                flags: c.flags,
            },
            ffx::ERROR,
        );
    }
    tracing::info!(
        output = ?c.max_upscale,
        render = ?c.max_render,
        quality,
        "upscaler (XeSS): context ready"
    );
    (
        Context {
            runtime: Some(Arc::new(Runtime {
                handle: Mutex::new(handle),
                output: c.max_upscale,
                quality,
                init_flags,
            })),
            flags: c.flags,
        },
        ffx::OK,
    )
}

fn legacy_state(ffx_state: u32) -> u32 {
    use windows::Win32::Graphics::Direct3D12::*;
    match ffx_state {
        ffx::STATE_UNORDERED_ACCESS => D3D12_RESOURCE_STATE_UNORDERED_ACCESS.0 as u32,
        ffx::STATE_COMPUTE_READ => D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE.0 as u32,
        _ => D3D12_RESOURCE_STATE_COMMON.0 as u32,
    }
}

pub(crate) fn dispatch(ctx: &Context, ctx_flags: u32, desc: *const u8, title_list: This) -> u32 {
    let _zone = larp_tracy::zone!("upscaler: XeSS dispatch");
    let Some(Ok(api)) = API.get() else {
        SKIPPED.fetch_add(1, Relaxed);
        return ffx::ERROR;
    };
    let Some(runtime) = ctx.runtime.clone() else {
        SKIPPED.fetch_add(1, Relaxed);
        return ffx::ERROR;
    };
    // SAFETY: the title's `ffxDispatchDescUpscale`.
    let title = unsafe { desc.cast::<DispatchUpscale>().read_unaligned() };
    let mut code = ffx::ERROR;
    crate::list::with_state(title_list, |list, state| {
        crate::cardzones::own(list, "layer: upscaler (XeSS)");
        let named = title.resources.map(|r| r.resource as This);
        let needs = |i: usize| {
            if i == OUTPUT {
                ffx::STATE_UNORDERED_ACCESS
            } else {
                ffx::STATE_COMPUTE_READ
            }
        };
        let moved: Vec<(usize, u32, u32)> = [0, 1, 2, 6]
            .into_iter()
            .filter(|&i| !named[i].is_null() && crate::resource::host_side(named[i]).is_some())
            .filter(|&i| title.resources[i].state & needs(i) == 0)
            .map(|i| {
                (
                    i,
                    legacy_state(title.resources[i].state),
                    legacy_state(needs(i)),
                )
            })
            .collect();
        for &(i, from, to) in &moved {
            crate::barriers::title_transition(list, named[i] as usize, u32::MAX, from, to);
        }
        let color = crate::dlss::input_resource(list, named[0]);
        let depth = crate::dlss::input_resource(list, named[1]);
        let mv = crate::dlss::input_resource(list, named[2]);
        let output = crate::dlss::output_resource(list, named[OUTPUT]);
        let mut result = None;
        if let (Some(color), Some(depth), Some(mv), Some(output)) = (color, depth, mv, output) {
            let handle = runtime.handle.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(set_vel) = api.set_velocity_scale {
                // SAFETY: live XeSS context handle.
                unsafe { set_vel(*handle, title.vectors_scale[0], title.vectors_scale[1]) };
            }
            let exec = XessD3D12ExecuteParams {
                color_texture: color.as_raw(),
                velocity_texture: mv.as_raw(),
                depth_texture: depth.as_raw(),
                exposure_scale_texture: std::ptr::null_mut(),
                responsive_pixel_mask_texture: std::ptr::null_mut(),
                output_texture: output.as_raw(),
                jitter_offset_x: title.jitter[0],
                jitter_offset_y: title.jitter[1],
                exposure_scale: if title.pre_exposure > 0.0 && title.pre_exposure.is_finite() {
                    title.pre_exposure
                } else {
                    1.0
                },
                reset_history: u32::from(title.reset != 0),
                input_width: title.render[0],
                input_height: title.render[1],
                input_color_base: Xess2d::default(),
                input_motion_vector_base: Xess2d::default(),
                input_depth_base: Xess2d::default(),
                input_responsive_mask_base: Xess2d::default(),
                reserved0: Xess2d::default(),
                output_color_base: Xess2d::default(),
                descriptor_heap: std::ptr::null_mut(),
                descriptor_heap_offset: 0,
            };
            // SAFETY: live XeSS context, open command list, and transitioned resources.
            result = Some(unsafe { (api.execute)(*handle, list.list.as_raw(), &exec) });
        } else {
            SKIPPED.fetch_add(1, Relaxed);
        }
        for &(i, from, to) in &moved {
            crate::barriers::title_transition(list, named[i] as usize, u32::MAX, to, from);
        }
        let Some(rc) = result else { return };
        state.after_foreign(list);
        list.hold(Box::new(runtime.clone()));
        if rc != XESS_RESULT_SUCCESS {
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Relaxed) {
                tracing::warn!(
                    rc,
                    output = ?runtime.output,
                    quality = runtime.quality,
                    init_flags = runtime.init_flags,
                    flags = ctx.flags,
                    "upscaler (XeSS): xessD3D12Execute failed (said once)"
                );
            }
            crate::cardzones::own(list, crate::cardzones::AFTER_UPSCALER);
            return;
        }
        EVALUATED.fetch_add(1, Relaxed);
        code = ffx::OK;
        crate::dlssfg::dispatched(
            list,
            title_list,
            &crate::dlssfg::Dispatched {
                depth: named[1],
                vectors: named[2],
                render: title.render,
                upscale: title.upscale,
                vectors_scale: title.vectors_scale,
                jitter: title.jitter,
                reset: title.reset != 0,
                planes: title.planes,
                fov: title.fov,
                depth_inverted: ctx_flags & DEPTH_INVERTED != 0,
                vectors_jittered: ctx_flags & MV_JITTERED != 0,
                vectors_at_output: ctx_flags & DISPLAY_RESOLUTION_MV != 0,
            },
        );
        crate::cardzones::own(list, crate::cardzones::AFTER_UPSCALER);
    });
    let _ = REQUIRED;
    code
}

#[cfg(feature = "diagnostics")]
pub(crate) fn report(frames: f64) -> String {
    let eval = EVALUATED.swap(0, Relaxed) as f64 / frames;
    let skip = SKIPPED.swap(0, Relaxed) as f64 / frames;
    format!("XeSS {eval:.2}/f (skipped {skip:.2})")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quality_mapping_covers_standard_ratios() {
        assert_eq!(quality_for([1920, 1080], [1920, 1080]), XESS_QUALITY_AA);
        assert_eq!(quality_for([1477, 831], [1920, 1080]), XESS_QUALITY_ULTRA_QUALITY);
        assert_eq!(quality_for([1280, 720], [1920, 1080]), XESS_QUALITY_QUALITY);
        assert_eq!(quality_for([1129, 635], [1920, 1080]), XESS_QUALITY_BALANCED);
        assert_eq!(quality_for([960, 540], [1920, 1080]), XESS_QUALITY_PERFORMANCE);
        assert_eq!(quality_for([640, 360], [1920, 1080]), XESS_QUALITY_ULTRA_PERFORMANCE);
    }

    #[test]
    fn init_flags_translate_ffx_create_flags() {
        let f = init_flags_for(DISPLAY_RESOLUTION_MV | DEPTH_INVERTED | MV_JITTERED);
        assert_ne!(f & XESS_INIT_FLAG_HIGH_RES_MV, 0);
        assert_ne!(f & XESS_INIT_FLAG_INVERTED_DEPTH, 0);
        assert_ne!(f & XESS_INIT_FLAG_JITTERED_MV, 0);
        assert_ne!(f & XESS_INIT_FLAG_ENABLE_AUTOEXPOSURE, 0);
    }
}
