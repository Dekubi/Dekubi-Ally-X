//! Dekubi temporal upscaler (`crate::dlss::DEKUBI_TEMPORAL`, choice 4):
//! pure Rust + HLSL compute temporal super-resolution and spectral sharpening.
//! Runs on any D3D12 GPU with zero external vendor DLLs.
//!
//! Ported from Dekubi Ally's `pssr_temporal_upscale.comp` +
//! `pssr_spectral_sharpen.comp` (GPL-3.0-or-later) to HLSL CS 5.0 and adapted
//! for linear HDR (Reinhard luma compression), reversed/standard depth,
//! Halton jitter, and FidelityFX motion-vector scaling.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile};
use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::PCSTR;

use crate::ffx::{self, Header};
use crate::host::transition;
use crate::object::This;

const SOURCE: &str = include_str!("dekubi_temporal.hlsl");
const TABLE: u32 = 5; // t0..t3 (4 SRVs) + u0 (1 UAV)
const TABLES: u32 = 64;
const CONSTANTS: u32 = 12;

const DISPLAY_RESOLUTION_MV: u32 = 1 << 1;
const DEPTH_INVERTED: u32 = 1 << 3;
const OUTPUT: usize = 6;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Constants {
    render_size: [f32; 2],
    upscale_size: [f32; 2],
    jitter: [f32; 2],
    vectors_scale: [f32; 2],
    reset_history: f32,
    depth_inverted: f32,
    vectors_at_output: f32,
    sharpness: f32,
}
const _: () = assert!(size_of::<Constants>() == CONSTANTS as usize * 4);

#[repr(C)]
#[derive(Clone, Copy)]
struct CreateUpscale {
    header: Header,
    flags: u32,
    max_render: [u32; 2],
    max_upscale: [u32; 2],
    _message: *mut c_void,
}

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

struct Shared {
    root: ID3D12RootSignature,
    upscale_pso: ID3D12PipelineState,
    sharpen_pso: ID3D12PipelineState,
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
    next: AtomicU32,
}

// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

static SHARED: OnceLock<Result<Shared, String>> = OnceLock::new();
static EVALUATED: AtomicU64 = AtomicU64::new(0);
static SKIPPED: AtomicU64 = AtomicU64::new(0);

fn compile(entry: &[u8]) -> Result<Vec<u8>, String> {
    let mut code: Option<ID3DBlob> = None;
    let mut errors: Option<ID3DBlob> = None;
    // SAFETY: valid HLSL source slice and NUL-terminated entry/target strings.
    let hr = unsafe {
        D3DCompile(
            SOURCE.as_ptr().cast(),
            SOURCE.len(),
            PCSTR(c"dekubi_temporal.hlsl".as_ptr().cast()),
            None,
            None,
            PCSTR(entry.as_ptr()),
            PCSTR(c"cs_5_0".as_ptr().cast()),
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut code,
            Some(&mut errors),
        )
    };
    if let Err(e) = hr {
        let msg = errors
            .map(|b| unsafe {
                std::str::from_utf8(std::slice::from_raw_parts(
                    b.GetBufferPointer().cast::<u8>(),
                    b.GetBufferSize(),
                ))
                .unwrap_or("")
                .to_owned()
            })
            .unwrap_or_default();
        return Err(format!("D3DCompile failed ({e}): {msg}"));
    }
    let blob = code.ok_or_else(|| "D3DCompile returned no bytecode".to_owned())?;
    // SAFETY: valid ID3DBlob pointer and byte length.
    let bytes = unsafe {
        std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize())
            .to_vec()
    };
    Ok(bytes)
}

fn shared(device: &ID3D12Device) -> Result<&'static Shared, String> {
    SHARED
        .get_or_init(|| Shared::new(device))
        .as_ref()
        .map_err(Clone::clone)
}

impl Shared {
    fn new(device: &ID3D12Device) -> Result<Shared, String> {
        let ranges = [
            D3D12_DESCRIPTOR_RANGE {
                RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
                NumDescriptors: 4,
                BaseShaderRegister: 0,
                RegisterSpace: 0,
                OffsetInDescriptorsFromTableStart: 0,
            },
            D3D12_DESCRIPTOR_RANGE {
                RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_UAV,
                NumDescriptors: 1,
                BaseShaderRegister: 0,
                RegisterSpace: 0,
                OffsetInDescriptorsFromTableStart: 4,
            },
        ];
        let params = [
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    Constants: D3D12_ROOT_CONSTANTS {
                        ShaderRegister: 0,
                        RegisterSpace: 0,
                        Num32BitValues: CONSTANTS,
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                        NumDescriptorRanges: ranges.len() as u32,
                        pDescriptorRanges: ranges.as_ptr(),
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
        ];
        let sampler = D3D12_STATIC_SAMPLER_DESC {
            Filter: D3D12_FILTER_MIN_MAG_LINEAR_MIP_POINT,
            AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            ComparisonFunc: D3D12_COMPARISON_FUNC_NEVER,
            MaxLOD: f32::MAX,
            ShaderRegister: 0,
            RegisterSpace: 0,
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            ..Default::default()
        };
        let desc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: params.len() as u32,
            pParameters: params.as_ptr(),
            NumStaticSamplers: 1,
            pStaticSamplers: &sampler,
            Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
        };
        let mut blob: Option<ID3DBlob> = None;
        // SAFETY: valid root signature description.
        unsafe {
            D3D12SerializeRootSignature(
                &desc,
                D3D_ROOT_SIGNATURE_VERSION_1,
                &mut blob,
                None,
            )
            .map_err(|e| format!("D3D12SerializeRootSignature: {e}"))?;
        }
        let blob = blob.ok_or_else(|| "root signature blob missing".to_owned())?;
        let root: ID3D12RootSignature = unsafe {
            device
                .CreateRootSignature(
                    0,
                    std::slice::from_raw_parts(
                        blob.GetBufferPointer().cast::<u8>(),
                        blob.GetBufferSize(),
                    ),
                )
                .map_err(|e| format!("CreateRootSignature: {e}"))?
        };
        let upscale_bc = compile(b"CSUpscale\0")?;
        let sharpen_bc = compile(b"CSSharpen\0")?;
        let make_pso = |bc: &[u8]| -> Result<ID3D12PipelineState, String> {
            let pso_desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::ManuallyDrop::new(Some(root.clone())),
                CS: D3D12_SHADER_BYTECODE {
                    pShaderBytecode: bc.as_ptr().cast(),
                    BytecodeLength: bc.len(),
                },
                ..Default::default()
            };
            let pso = unsafe {
                device
                    .CreateComputePipelineState(&pso_desc)
                    .map_err(|e| format!("CreateComputePipelineState: {e}"))?
            };
            // Drop the ManuallyDrop clone cleanly.
            let _ = std::mem::ManuallyDrop::into_inner(pso_desc.pRootSignature);
            Ok(pso)
        };
        let upscale_pso = make_pso(&upscale_bc)?;
        let sharpen_pso = make_pso(&sharpen_bc)?;

        let heap_desc = D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            NumDescriptors: TABLE * TABLES,
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            NodeMask: 0,
        };
        let views: ID3D12DescriptorHeap = unsafe {
            device
                .CreateDescriptorHeap(&heap_desc)
                .map_err(|e| format!("CreateDescriptorHeap: {e}"))?
        };
        let cpu = unsafe { views.GetCPUDescriptorHandleForHeapStart().ptr };
        let gpu = unsafe { views.GetGPUDescriptorHandleForHeapStart().ptr };
        let step = unsafe {
            device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV)
        };
        Ok(Shared {
            root,
            upscale_pso,
            sharpen_pso,
            views,
            cpu,
            gpu,
            step,
            next: AtomicU32::new(0),
        })
    }

    fn alloc_table(&self) -> (usize, u64) {
        let slot = self.next.fetch_add(1, Relaxed) % TABLES;
        let off = u64::from(slot * TABLE) * u64::from(self.step);
        (self.cpu + off as usize, self.gpu + off)
    }
}

fn history_pair<T>(mut allocate: impl FnMut() -> Option<T>) -> Option<[T; 2]> {
    Some([allocate()?, allocate()?])
}

struct History {
    size: [u32; 2],
    tex: [ID3D12Resource; 2],
    cur: usize,
    valid: bool,
}

// SAFETY: D3D12 resources are free-threaded; serialized by Mutex.
unsafe impl Send for History {}
unsafe impl Sync for History {}

pub(crate) struct Context {
    history: Arc<Mutex<Option<History>>>,
    max_upscale: [u32; 2],
}

pub fn prepare() -> Result<String, String> {
    let Some(host) = crate::host::host() else {
        return Err("host D3D12 device not initialized".to_owned());
    };
    shared(&host.device)?;
    Ok("Dekubi temporal (HLSL compute, any GPU)".to_owned())
}

pub fn ready() -> bool {
    SHARED.get().is_some_and(Result::is_ok)
}

pub(crate) fn create(desc: *const u8) -> (Context, u32) {
    // SAFETY: `desc` is the title's `ffxCreateContextDescUpscale`.
    let c = unsafe { desc.cast::<CreateUpscale>().read_unaligned() };
    tracing::info!(
        render = ?c.max_render,
        upscale = ?c.max_upscale,
        "upscaler (Dekubi temporal): context ready"
    );
    (
        Context {
            history: Arc::new(Mutex::new(None)),
            max_upscale: c.max_upscale,
        },
        ffx::OK,
    )
}

fn srv_format(fmt: DXGI_FORMAT) -> DXGI_FORMAT {
    match fmt {
        DXGI_FORMAT_D32_FLOAT | DXGI_FORMAT_R32_TYPELESS => DXGI_FORMAT_R32_FLOAT,
        DXGI_FORMAT_D24_UNORM_S8_UINT | DXGI_FORMAT_R24G8_TYPELESS => {
            DXGI_FORMAT_R24_UNORM_X8_TYPELESS
        }
        DXGI_FORMAT_D32_FLOAT_S8X24_UINT | DXGI_FORMAT_R32G8X24_TYPELESS => {
            DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS
        }
        DXGI_FORMAT_D16_UNORM | DXGI_FORMAT_R16_TYPELESS => DXGI_FORMAT_R16_UNORM,
        DXGI_FORMAT_R16G16B16A16_TYPELESS => DXGI_FORMAT_R16G16B16A16_FLOAT,
        DXGI_FORMAT_R8G8B8A8_TYPELESS => DXGI_FORMAT_R8G8B8A8_UNORM,
        DXGI_FORMAT_B8G8R8A8_TYPELESS => DXGI_FORMAT_B8G8R8A8_UNORM,
        DXGI_FORMAT_R10G10B10A2_TYPELESS => DXGI_FORMAT_R10G10B10A2_UNORM,
        DXGI_FORMAT_R11G11B10_FLOAT => DXGI_FORMAT_R11G11B10_FLOAT,
        other => other,
    }
}

fn uav_format(fmt: DXGI_FORMAT) -> DXGI_FORMAT {
    match fmt {
        DXGI_FORMAT_R16G16B16A16_TYPELESS => DXGI_FORMAT_R16G16B16A16_FLOAT,
        DXGI_FORMAT_R8G8B8A8_TYPELESS | DXGI_FORMAT_R8G8B8A8_UNORM_SRGB => {
            DXGI_FORMAT_R8G8B8A8_UNORM
        }
        DXGI_FORMAT_B8G8R8A8_TYPELESS | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB => {
            DXGI_FORMAT_B8G8R8A8_UNORM
        }
        DXGI_FORMAT_R10G10B10A2_TYPELESS => DXGI_FORMAT_R10G10B10A2_UNORM,
        other => other,
    }
}

fn make_history_tex(device: &ID3D12Device, size: [u32; 2]) -> Option<ID3D12Resource> {
    let heap = D3D12_HEAP_PROPERTIES {
        Type: D3D12_HEAP_TYPE_DEFAULT,
        ..Default::default()
    };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(size[0].max(1)),
        Height: size[1].max(1),
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    let mut out: Option<ID3D12Resource> = None;
    unsafe {
        device
            .CreateCommittedResource(
                &heap,
                D3D12_HEAP_FLAG_NONE,
                &desc,
                D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                None,
                &mut out,
            )
            .ok()?;
    }
    out
}

fn write_srv(device: &ID3D12Device, res: &ID3D12Resource, cpu: usize) {
    let fmt = srv_format(unsafe { res.GetDesc().Format });
    let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: fmt,
        ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Texture2D: D3D12_TEX2D_SRV {
                MipLevels: 1,
                ..Default::default()
            },
        },
    };
    unsafe {
        device.CreateShaderResourceView(res, Some(&desc), D3D12_CPU_DESCRIPTOR_HANDLE { ptr: cpu });
    }
}

fn write_uav(device: &ID3D12Device, res: &ID3D12Resource, cpu: usize) {
    let fmt = uav_format(unsafe { res.GetDesc().Format });
    let desc = D3D12_UNORDERED_ACCESS_VIEW_DESC {
        Format: fmt,
        ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
        Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
            Texture2D: D3D12_TEX2D_UAV {
                MipSlice: 0,
                PlaneSlice: 0,
            },
        },
    };
    unsafe {
        device.CreateUnorderedAccessView(
            res,
            None,
            Some(&desc),
            D3D12_CPU_DESCRIPTOR_HANDLE { ptr: cpu },
        );
    }
}

fn legacy_state(ffx_state: u32) -> u32 {
    match ffx_state {
        ffx::STATE_UNORDERED_ACCESS => D3D12_RESOURCE_STATE_UNORDERED_ACCESS.0 as u32,
        ffx::STATE_COMPUTE_READ => D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE.0 as u32,
        _ => D3D12_RESOURCE_STATE_COMMON.0 as u32,
    }
}

pub(crate) fn dispatch(ctx: &Context, ctx_flags: u32, desc: *const u8, title_list: This) -> u32 {
    let _zone = larp_tracy::zone!("upscaler: Dekubi temporal dispatch");
    let Some(host) = crate::host::host() else {
        SKIPPED.fetch_add(1, Relaxed);
        return ffx::ERROR;
    };
    let Ok(sh) = shared(&host.device) else {
        SKIPPED.fetch_add(1, Relaxed);
        return ffx::ERROR;
    };
    // SAFETY: the title's `ffxDispatchDescUpscale`.
    let title = unsafe { desc.cast::<DispatchUpscale>().read_unaligned() };
    let upscale = [
        if title.upscale[0] > 0 {
            title.upscale[0]
        } else {
            ctx.max_upscale[0]
        },
        if title.upscale[1] > 0 {
            title.upscale[1]
        } else {
            ctx.max_upscale[1]
        },
    ];
    let mut code = ffx::ERROR;
    crate::list::with_state(title_list, |list, state| {
        crate::cardzones::own(list, "layer: upscaler (Dekubi temporal)");
        let named = title.resources.map(|r| r.resource as This);
        let needs = |i: usize| {
            if i == OUTPUT {
                ffx::STATE_UNORDERED_ACCESS
            } else {
                ffx::STATE_COMPUTE_READ
            }
        };
        let moved: smallvec::SmallVec<[(usize, u32, u32); 4]> = [0, 1, 2, 6]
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
        let mut ran_ok = false;
        if let (Some(color), Some(depth), Some(mv), Some(output)) = (color, depth, mv, output) {
            let mut hguard = ctx.history.lock().unwrap_or_else(|e| e.into_inner());
            if hguard.as_ref().is_none_or(|h| h.size != upscale) {
                // Drop the obsolete pair before allocating its replacement.
                // Submitted lists hold their own references through retirement.
                // Never dispatch with the old extent if either allocation fails.
                *hguard = None;
                *hguard = history_pair(|| make_history_tex(&host.device, upscale)).map(|tex| History {
                    size: upscale,
                    tex,
                    cur: 0,
                    valid: false,
                });
            }
            if let Some(hist) = hguard.as_mut() {
                let prev_idx = hist.cur;
                let next_idx = 1 - prev_idx;
                let prev_tex = hist.tex[prev_idx].clone();
                let next_tex = hist.tex[next_idx].clone();
                let reset = title.reset != 0 || !hist.valid;
                hist.cur = next_idx;
                hist.valid = true;

                let sharpness = crate::sharpen::strength().max(0.15);
                let consts = Constants {
                    render_size: [title.render[0] as f32, title.render[1] as f32],
                    upscale_size: [upscale[0] as f32, upscale[1] as f32],
                    jitter: title.jitter,
                    vectors_scale: title.vectors_scale,
                    reset_history: if reset { 1.0 } else { 0.0 },
                    depth_inverted: if ctx_flags & DEPTH_INVERTED != 0 {
                        1.0
                    } else {
                        0.0
                    },
                    vectors_at_output: if ctx_flags & DISPLAY_RESOLUTION_MV != 0 {
                        1.0
                    } else {
                        0.0
                    },
                    sharpness,
                };
                let gx = upscale[0].div_ceil(8);
                let gy = upscale[1].div_ceil(8);

                // Pass 1: Temporal upscale -> next_tex
                let (cpu1, gpu1) = sh.alloc_table();
                let step = sh.step as usize;
                write_srv(&host.device, color, cpu1);
                write_srv(&host.device, depth, cpu1 + step);
                write_srv(&host.device, mv, cpu1 + 2 * step);
                write_srv(&host.device, &prev_tex, cpu1 + 3 * step);
                write_uav(&host.device, &next_tex, cpu1 + 4 * step);

                // Pass 2: Spectral sharpen next_tex -> output
                let (cpu2, gpu2) = sh.alloc_table();
                write_srv(&host.device, &next_tex, cpu2);
                write_srv(&host.device, &next_tex, cpu2 + step);
                write_srv(&host.device, &next_tex, cpu2 + 2 * step);
                write_srv(&host.device, &next_tex, cpu2 + 3 * step);
                write_uav(&host.device, output, cpu2 + 4 * step);

                unsafe {
                    list.list.ResourceBarrier(&[transition(
                        &next_tex,
                        D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                        D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                    )]);
                    list.list.SetDescriptorHeaps(&[Some(sh.views.clone())]);
                    list.list.SetComputeRootSignature(&sh.root);
                    list.list.SetPipelineState(&sh.upscale_pso);
                    list.list.SetComputeRoot32BitConstants(
                        0,
                        CONSTANTS,
                        (&raw const consts).cast(),
                        0,
                    );
                    list.list
                        .SetComputeRootDescriptorTable(1, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: gpu1 });
                    list.list.Dispatch(gx, gy, 1);

                    list.list.ResourceBarrier(&[transition(
                        &next_tex,
                        D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                        D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                    )]);
                    list.list.SetPipelineState(&sh.sharpen_pso);
                    list.list.SetComputeRoot32BitConstants(
                        0,
                        CONSTANTS,
                        (&raw const consts).cast(),
                        0,
                    );
                    list.list
                        .SetComputeRootDescriptorTable(1, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: gpu2 });
                    list.list.Dispatch(gx, gy, 1);
                }
                list.hold(Box::new((prev_tex, next_tex)));
                ran_ok = true;
            }
        } else if let Some(hist) = ctx
            .history
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
        {
            // Motion vectors on the next dispatch describe the missing frame.
            hist.valid = false;
        }
        for &(i, from, to) in &moved {
            crate::barriers::title_transition(list, named[i] as usize, u32::MAX, to, from);
        }
        if ran_ok {
            state.after_foreign(list);
            EVALUATED.fetch_add(1, Relaxed);
            code = ffx::OK;
            crate::dlssfg::dispatched(
                list,
                title_list,
                &crate::dlssfg::Dispatched {
                    depth: named[1],
                    vectors: named[2],
                    render: title.render,
                    upscale,
                    vectors_scale: title.vectors_scale,
                    jitter: title.jitter,
                    reset: title.reset != 0,
                    planes: title.planes,
                    fov: title.fov,
                    depth_inverted: ctx_flags & DEPTH_INVERTED != 0,
                    vectors_jittered: false,
                    vectors_at_output: ctx_flags & DISPLAY_RESOLUTION_MV != 0,
                },
            );
        } else {
            SKIPPED.fetch_add(1, Relaxed);
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Relaxed) {
                tracing::warn!("upscaler (Dekubi temporal): dispatch skipped (missing resource or history)");
            }
        }
        crate::cardzones::own(list, "the title's work behind its upscaler dispatch");
    });
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_needs_both_textures_and_stops_at_first_failure() {
        let mut attempts = 0;
        assert_eq!(
            history_pair(|| {
                attempts += 1;
                None::<u8>
            }),
            None
        );
        assert_eq!(attempts, 1);
        let mut textures = [1].into_iter();
        assert_eq!(history_pair(|| textures.next()), None);
        let mut textures = [1, 2].into_iter();
        assert_eq!(history_pair(|| textures.next()), Some([1, 2]));
    }

    #[test]
    fn hlsl_shaders_compile_cleanly() {
        let up = compile(b"CSUpscale\0").expect("CSUpscale must compile");
        let sh = compile(b"CSSharpen\0").expect("CSSharpen must compile");
        assert!(!up.is_empty());
        assert!(!sh.is_empty());
    }
}
