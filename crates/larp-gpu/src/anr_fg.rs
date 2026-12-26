//! Any-GPU frame generation by optical flow, the fifth of [`crate::dlssfg`]'s generators: **ANR-FG** (bidirectional
//! 2-level coarse-to-fine block matching with occlusion rejection) and **LSFG** (single-pass dense flow with an adaptive
//! sharpen). Neither needs a vendor runtime, the title's depth or motion vectors, or its upscaler: only two pictures, so
//! they run on any Direct3D 12 card and generate one to three frames to each of the title's (2x to 4x).
//!
//! Ported from Dekubi-Ally-X's `anr_fg.rs` (GPL-3.0-or-later) onto larp (GPL-3.0-or-later). What differs there: the
//! shader is a compute pass writing the generated frame's UAV (`anr_fg.hlsl`), the frames are shown and paced by
//! [`crate::dlssfg`]'s pacer thread (the present thread never sleeps), the interpolation reads the title's picture
//! without its interface where [`crate::hudless`] has one, and [`crate::mvfg::interface`] puts the interface back over
//! the generated frames unmoved. The luma thresholds follow the picture's range ([`thresholds`]).
//!
//! `DEKUBI_ANR_FG` (`anr` or `lsfg`; anything else, or unset: off) and `DEKUBI_ANR_FG_MULT` (2 to 4, default 2)
//! start it; another generator asked for by name or count keeps it off ([`crate::dlssfg`]).

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::host::transition;
use crate::mvfg::{HISTORY_REST, make_resource, read_format, texture_desc, write_format};

const SOURCE: &str = include_str!("anr_fg.hlsl");

/// The most frames generated to one of the title's (4x).
pub(crate) const MOST: u32 = 3;

/// Descriptors in one generated frame's table: t0 the frame before, t1 the title's, u0 the output.
const TABLE: u32 = 4;
/// Tables in our heap, used as a ring: each lasts until its list has run.
const TABLES: u32 = 32;
/// The constants' 32-bit values (`Constants` in the shader).
const CONSTANTS: u32 = 12;

/// Which of the two interpolators.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Anr,
    Lsfg,
}

impl Mode {
    /// `DEKUBI_ANR_FG`'s value: `anr`, `anr-fg`, `anrfg`, `lsfg` or `lossless`; anything else is off.
    pub(crate) fn parse(raw: &str) -> Option<Mode> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "anr" | "anr-fg" | "anrfg" => Some(Mode::Anr),
            "lsfg" | "lossless" => Some(Mode::Lsfg),
            _ => None,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Mode::Anr => "ANR-FG",
            Mode::Lsfg => "LSFG",
        }
    }

    fn define(self) -> u32 {
        self as u32
    }
}

/// `DEKUBI_ANR_FG_MULT`'s value: the whole frame rate multiplier, clamped to 2..=4; unset or not a number: 2.
pub(crate) fn parse_multiplier(raw: Option<&str>) -> u32 {
    raw.and_then(|v| v.trim().parse::<u32>().ok())
        .map_or(2, |n| n.clamp(2, 4))
}

/// The mode and multiplier the environment asks for, read once; `None`: off.
pub(crate) fn config() -> Option<(Mode, u32)> {
    static CONFIG: OnceLock<Option<(Mode, u32)>> = OnceLock::new();
    *CONFIG.get_or_init(|| {
        let mode = Mode::parse(&std::env::var("DEKUBI_ANR_FG").ok()?)?;
        Some((
            mode,
            parse_multiplier(std::env::var("DEKUBI_ANR_FG_MULT").ok().as_deref()),
        ))
    })
}

/// The interpolator in use (ANR-FG where only the generator was asked for, not by the environment).
pub(crate) fn mode() -> Mode {
    config().map_or(Mode::Anr, |(mode, _)| mode)
}

/// The range a picture's values are in, which decides what a luma difference of a given size means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Range {
    /// 0..1, gamma-encoded.
    Sdr,
    /// FP16 scRGB: linear, 1.0 is 80 nits and a title's white is 2 to 3 times that, highlights far beyond.
    ScRgb,
    /// HDR10: PQ-encoded 0..1 over 0 to 10000 nits.
    Hdr10,
}

/// The range of a picture of `format`; `hdr10`: the swap chain presents HDR10 ([`crate::hdr::hdr_active`]).
pub(crate) fn range_of(format: DXGI_FORMAT, hdr10: bool) -> Range {
    match read_format(format) {
        DXGI_FORMAT_R16G16B16A16_FLOAT => Range::ScRgb,
        DXGI_FORMAT_R10G10B10A2_UNORM if hdr10 => Range::Hdr10,
        _ => Range::Sdr,
    }
}

/// The shader's thresholds for one mode and range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Thresholds {
    /// A pixel whose mean colour difference is under this is still: blended in place.
    pub static_diff: f32,
    /// A best match whose error is over this is a scene cut or an occlusion: blended in place.
    pub scene_cut: f32,
    /// ANR-FG's confidence is `1 - error * confidence`.
    pub confidence: f32,
}

/// The thresholds for `mode` on a picture of `range`. The SDR figures are the ones Dekubi-Ally-X tuned on 0..1 pictures;
/// the others scale them by what a difference of the same visible size is in the range's code values: scRGB's
/// 2.5 (a title's white at about 200 nits, 2.5 times 80), HDR10's 0.6 (PQ puts a 200-nit white at about 0.58, so the same
/// visible change is that much smaller in code value).
pub(crate) fn thresholds(mode: Mode, range: Range) -> Thresholds {
    let (static_diff, scene_cut) = match mode {
        Mode::Anr => (0.008, 0.22),
        Mode::Lsfg => (0.01, 0.20),
    };
    let k = match range {
        Range::Sdr => 1.0,
        Range::ScRgb => 2.5,
        Range::Hdr10 => 0.6,
    };
    Thresholds {
        static_diff: static_diff * k,
        scene_cut: scene_cut * k,
        confidence: 4.0 / k,
    }
}

/// LSFG's sharpen strength; ANR-FG's shader has none.
fn sharpness(mode: Mode) -> f32 {
    match mode {
        Mode::Anr => 0.15,
        Mode::Lsfg => 0.25,
    }
}

/// `Constants` in the shader.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Constants {
    alpha: f32,
    inv_w: f32,
    inv_h: f32,
    sharpness: f32,
    static_t: f32,
    cut_t: f32,
    conf_mul: f32,
    width: u32,
    height: u32,
    pad: [u32; 3],
}
const _: () = assert!(size_of::<Constants>() == CONSTANTS as usize * 4);

/// What one generation is given.
pub(crate) struct Frame<'a> {
    /// The title's picture (or the one without its interface: `bare`), in the state of a shader's read outside the
    /// pixel stage; and the generated ones' textures, in that of unordered access. Each is left as it was.
    pub picture: &'a ID3D12Resource,
    pub outputs: &'a [ID3D12Resource],
    pub size: [u32; 2],
    pub format: DXGI_FORMAT,
    /// `picture` is the one without the interface.
    pub bare: bool,
    pub reset: bool,
}

struct Shared {
    root: ID3D12RootSignature,
    pso: ID3D12PipelineState,
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
    next: AtomicU32,
}

// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Shared {}
// SAFETY: as above.
unsafe impl Sync for Shared {}

static SHARED: OnceLock<Result<Shared, String>> = OnceLock::new();

/// Start only for optical flow. A completed failure goes through the same
/// provider refusal path as a synchronous creation error. Never wait for
/// compilation on present, even when first enabled through the menu.
pub(crate) fn prepared(device: &ID3D12Device) -> bool {
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        // host() is process-static. Hold an owned device reference and
        // never borrow a swap chain, list or other presenter-owned object.
        let device = device.clone();
        let spawned = std::thread::Builder::new()
            .name("larp-optical-flow".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(|| Shared::new(&device))
                    .unwrap_or_else(|_| Err("optical flow worker panicked".into()));
                let _ = SHARED.set(result);
            });
        if let Err(error) = spawned {
            let _ = SHARED.set(Err(format!("starting optical flow worker: {error}")));
        }
    });
    SHARED.get().is_some()
}

fn shared() -> Result<&'static Shared, String> {
    SHARED
        .get()
        .ok_or("optical flow is still preparing")?
        .as_ref()
        .map_err(Clone::clone)
}

impl Shared {
    fn new(device: &ID3D12Device) -> Result<Shared, String> {
        let ranges = [
            D3D12_DESCRIPTOR_RANGE {
                RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
                NumDescriptors: 2,
                BaseShaderRegister: 0,
                RegisterSpace: 0,
                OffsetInDescriptorsFromTableStart: 0,
            },
            D3D12_DESCRIPTOR_RANGE {
                RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_UAV,
                NumDescriptors: 1,
                BaseShaderRegister: 0,
                RegisterSpace: 0,
                OffsetInDescriptorsFromTableStart: 2,
            },
        ];
        let params = [
            crate::host::root_param_constants(0, CONSTANTS),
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
        // As the source's: linear between texels, no mips.
        let sampler = D3D12_STATIC_SAMPLER_DESC {
            Filter: D3D12_FILTER_MIN_MAG_LINEAR_MIP_POINT,
            AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            ComparisonFunc: D3D12_COMPARISON_FUNC_NEVER,
            MaxLOD: f32::MAX,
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
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        let mode = mode();
        let started = std::time::Instant::now();
        let source = format!("#define MODE {}\n{SOURCE}", mode.define());
        let cache_path = shader_cache_path(mode, &source);
        let read_start = std::time::Instant::now();
        let hit = cache_path.as_deref().and_then(read_cached_bytecode);
        let read_us = read_start.elapsed().as_micros() as u64;
        let mut compile_us = 0;
        let mut write_us = 0;
        let mut compile = || {
            let start = std::time::Instant::now();
            let bytes = crate::host::compile(
                &source,
                windows::core::s!("main"),
                windows::core::s!("cs_5_1"),
            )
            .map_err(|e| format!("its shader did not compile ({e})"))?;
            compile_us = start.elapsed().as_micros() as u64;
            Ok::<_, String>(bytes)
        };
        let mut write = |bytes: &[u8]| {
            if let Some(path) = cache_path.as_deref() {
                let start = std::time::Instant::now();
                write_cached_bytecode(path, bytes);
                write_us = start.elapsed().as_micros() as u64;
            }
        };
        let (code, cached) = match hit {
            Some(bytes) => (bytes, true),
            None => {
                let compiled = compile()?;
                write(&compiled);
                (compiled, false)
            }
        };
        let root_start = std::time::Instant::now();
        let mut pso_us = 0;
        let mut pso_attempts = 0;
        let (root_us, heap_us);
        // SAFETY: the description points at the live parameters, ranges and sampler; the blob's bytes and the shader
        // code are used before they are dropped; plain heap creation and queries.
        let (root, pso, views, cached) = unsafe {
            let mut blob: Option<windows::Win32::Graphics::Direct3D::ID3DBlob> = None;
            D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)
                .map_err(|e| format!("its root signature ({e})"))?;
            let blob = blob.ok_or("its root signature (no blob)")?;
            let bytes = std::slice::from_raw_parts(
                blob.GetBufferPointer().cast::<u8>(),
                blob.GetBufferSize(),
            );
            let root: ID3D12RootSignature = device
                .CreateRootSignature(0, bytes)
                .map_err(|e| format!("its root signature ({e})"))?;
            root_us = root_start.elapsed().as_micros() as u64;
            // Include both calls if the driver rejects the cached DXBC.
            let mut make_pso = |bytecode: &[u8]| -> windows::core::Result<ID3D12PipelineState> {
                let start = std::time::Instant::now();
                let result = device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&root),
                    CS: D3D12_SHADER_BYTECODE {
                        pShaderBytecode: bytecode.as_ptr().cast(),
                        BytecodeLength: bytecode.len(),
                    },
                    ..Default::default()
                });
                pso_us += start.elapsed().as_micros() as u64;
                pso_attempts += 1;
                result
            };
            let (pso, used_cache) = match make_pso(&code) {
                Ok(pso) => (pso, cached),
                Err(_) if cached => {
                    if let Some(path) = cache_path.as_deref() {
                        let _ = std::fs::remove_file(path);
                    }
                    let recompiled = compile()?;
                    let pso = make_pso(&recompiled)
                        .map_err(|e| format!("its pipeline ({e})"))?;
                    write(&recompiled);
                    (pso, false)
                }
                Err(e) => return Err(format!("its pipeline ({e})")),
            };
            let heap_start = std::time::Instant::now();
            let views: ID3D12DescriptorHeap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: kind,
                    NumDescriptors: TABLE * TABLES,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })
                .map_err(|e| format!("its heap ({e})"))?;
            heap_us = heap_start.elapsed().as_micros() as u64;
            (root, pso, views, used_cache)
        };
        tracing::info!(
            ms = started.elapsed().as_millis() as u64,
            mode = mode.label(),
            cached,
            dxbc_read_us = read_us,
            compile_us,
            dxbc_write_us = write_us,
            root_us,
            pso_us,
            pso_attempts,
            heap_us,
            "optical-flow frame generation: pipeline ready"
        );
        // SAFETY: plain queries of a live heap and device.
        unsafe {
            Ok(Shared {
                cpu: views.GetCPUDescriptorHandleForHeapStart().ptr,
                gpu: views.GetGPUDescriptorHandleForHeapStart().ptr,
                step: device.GetDescriptorHandleIncrementSize(kind),
                views,
                root,
                pso,
                next: AtomicU32::new(0),
            })
        }
    }
}

/// The frame before: our copy of the picture it was generated from, and whether that was the one without the interface.
struct History {
    picture: ID3D12Resource,
    valid: bool,
    bare: bool,
}

/// A frame generation context: for pictures of one size and format.
pub(crate) struct Context {
    size: [u32; 2],
    format: DXGI_FORMAT,
    mode: Mode,
    history: Mutex<History>,
    /// The card memory it took, in bytes.
    pub(crate) memory: u64,
}

// SAFETY: D3D12 objects are free-threaded; the history is behind its lock.
unsafe impl Send for Context {}
// SAFETY: as above.
unsafe impl Sync for Context {}

impl Context {
    pub(crate) fn make(size: [u32; 2], format: DXGI_FORMAT) -> Result<Context, String> {
        shared()?;
        let picture = make_resource(
            &texture_desc(size, format, D3D12_RESOURCE_FLAG_NONE),
            HISTORY_REST,
            "the picture before",
        )?;
        let per_pixel = if read_format(format) == DXGI_FORMAT_R16G16B16A16_FLOAT {
            8
        } else {
            4
        };
        Ok(Context {
            size,
            format,
            mode: mode(),
            history: Mutex::new(History {
                picture,
                valid: false,
                bare: false,
            }),
            memory: per_pixel * u64::from(size[0]) * u64::from(size[1]),
        })
    }

    /// Records the generation of `f.outputs.len()` frames between the frame before and `f.picture` on `list`, at even
    /// steps, and then keeps `f.picture` as the frame before. The first frame, a reset, or one whose frame before was
    /// not of the same kind (with or without the interface): the generated frames are `f.picture`. Err: what failed.
    pub(crate) fn generate(
        &self,
        list: &ID3D12GraphicsCommandList,
        f: &Frame,
    ) -> Result<(), String> {
        let host = crate::host::host().ok_or("no host device")?;
        let device = &host.device;
        let shared = shared()?;
        if f.size != self.size || f.format != self.format {
            return Err(format!(
                "the frame ({}x{} format {}) does not fit the context",
                f.size[0], f.size[1], f.format.0
            ));
        }
        let count = f.outputs.len().min(MOST as usize);
        if count == 0 {
            return Ok(());
        }
        let mut history = self.history.lock().unwrap_or_else(|e| e.into_inner());
        let show_b = !history.valid || f.reset || history.bare != f.bare;
        let t = thresholds(self.mode, range_of(f.format, crate::hdr::hdr_active()));
        let first = shared.next.fetch_add(count as u32, Relaxed);
        let srv = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: read_format(f.format),
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_SRV {
                    MostDetailedMip: 0,
                    MipLevels: 1,
                    ..Default::default()
                },
            },
        };
        let uav = D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: write_format(f.format),
            ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_UAV {
                    MipSlice: 0,
                    PlaneSlice: 0,
                },
            },
        };
        let mut tables = Vec::with_capacity(count);
        for k in 0..count {
            let slot = (first + k as u32) % TABLES * TABLE;
            let cpu = |at: u32| D3D12_CPU_DESCRIPTOR_HANDLE {
                ptr: shared.cpu + ((slot + at) * shared.step) as usize,
            };
            // SAFETY: live resources and slots of our heap.
            unsafe {
                device.CreateShaderResourceView(&history.picture, Some(&srv), cpu(0));
                device.CreateShaderResourceView(f.picture, Some(&srv), cpu(1));
                device.CreateUnorderedAccessView(
                    &f.outputs[k],
                    None::<&ID3D12Resource>,
                    Some(&uav),
                    cpu(2),
                );
            }
            tables.push(D3D12_GPU_DESCRIPTOR_HANDLE {
                ptr: shared.gpu + u64::from(slot * shared.step),
            });
        }
        // SAFETY: an open list; our heap, root signature and pipeline, live for the run; tables written above; the
        // caller's resources and our history live until the list has run.
        unsafe {
            list.SetDescriptorHeaps(&[Some(shared.views.clone())]);
            list.SetComputeRootSignature(&shared.root);
            list.SetPipelineState(&shared.pso);
            for (k, &table) in tables.iter().enumerate() {
                let c = Constants {
                    alpha: if show_b {
                        1.0
                    } else {
                        (k + 1) as f32 / (count + 1) as f32
                    },
                    inv_w: 1.0 / f.size[0] as f32,
                    inv_h: 1.0 / f.size[1] as f32,
                    sharpness: sharpness(self.mode),
                    static_t: t.static_diff,
                    cut_t: t.scene_cut,
                    conf_mul: t.confidence,
                    width: f.size[0],
                    height: f.size[1],
                    pad: [0; 3],
                };
                list.SetComputeRoot32BitConstants(0, CONSTANTS, (&c as *const Constants).cast(), 0);
                list.SetComputeRootDescriptorTable(1, table);
                list.Dispatch(f.size[0].div_ceil(8), f.size[1].div_ceil(8), 1);
            }
            // This frame becomes the frame before.
            list.ResourceBarrier(&[
                transition(
                    f.picture,
                    D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                ),
                transition(
                    &history.picture,
                    HISTORY_REST,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                ),
            ]);
            list.CopyResource(&history.picture, f.picture);
            list.ResourceBarrier(&[
                transition(
                    f.picture,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                    D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                ),
                transition(
                    &history.picture,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                    HISTORY_REST,
                ),
            ]);
        }
        history.valid = true;
        history.bare = f.bare;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_parse_and_labels() {
        for v in ["anr", "ANR-FG", " anrfg "] {
            assert_eq!(Mode::parse(v), Some(Mode::Anr), "{v:?}");
        }
        for v in ["lsfg", "Lossless"] {
            assert_eq!(Mode::parse(v), Some(Mode::Lsfg), "{v:?}");
        }
        for v in ["", "off", "0", "dlss"] {
            assert_eq!(Mode::parse(v), None, "{v:?}");
        }
        assert_eq!((Mode::Anr.label(), Mode::Lsfg.label()), ("ANR-FG", "LSFG"));
    }

    #[test]
    fn multiplier_is_clamped_to_2_through_4() {
        assert_eq!(parse_multiplier(None), 2);
        assert_eq!(parse_multiplier(Some("junk")), 2);
        assert_eq!(parse_multiplier(Some("-3")), 2);
        assert_eq!(parse_multiplier(Some("0")), 2);
        assert_eq!(parse_multiplier(Some("1")), 2);
        assert_eq!(parse_multiplier(Some(" 3 ")), 3);
        assert_eq!(parse_multiplier(Some("4")), 4);
        assert_eq!(parse_multiplier(Some("9")), 4);
        assert_eq!(MOST, 4 - 1);
    }

    #[test]
    fn range_follows_format_and_hdr_mode() {
        assert_eq!(range_of(DXGI_FORMAT_R8G8B8A8_UNORM, false), Range::Sdr);
        assert_eq!(range_of(DXGI_FORMAT_R8G8B8A8_UNORM, true), Range::Sdr);
        assert_eq!(range_of(DXGI_FORMAT_R10G10B10A2_UNORM, false), Range::Sdr);
        assert_eq!(range_of(DXGI_FORMAT_R10G10B10A2_UNORM, true), Range::Hdr10);
        assert_eq!(
            range_of(DXGI_FORMAT_R16G16B16A16_FLOAT, false),
            Range::ScRgb
        );
        assert_eq!(
            range_of(DXGI_FORMAT_R16G16B16A16_TYPELESS, true),
            Range::ScRgb
        );
    }

    #[test]
    fn thresholds_are_scaled_to_the_range() {
        let sdr = thresholds(Mode::Anr, Range::Sdr);
        assert_eq!(
            sdr,
            Thresholds {
                static_diff: 0.008,
                scene_cut: 0.22,
                confidence: 4.0
            }
        );
        let lsfg = thresholds(Mode::Lsfg, Range::Sdr);
        assert_eq!((lsfg.static_diff, lsfg.scene_cut), (0.01, 0.20));
        let scrgb = thresholds(Mode::Anr, Range::ScRgb);
        assert!((scrgb.static_diff - 0.02).abs() < 1e-6 && (scrgb.scene_cut - 0.55).abs() < 1e-6);
        assert!((scrgb.confidence - 1.6).abs() < 1e-6);
        let pq = thresholds(Mode::Anr, Range::Hdr10);
        assert!((pq.static_diff - 0.0048).abs() < 1e-6 && (pq.scene_cut - 0.132).abs() < 1e-6);
        // The confidence's span (error 0 to 1/confidence) stays the same share of the cut.
        for range in [Range::Sdr, Range::ScRgb, Range::Hdr10] {
            let t = thresholds(Mode::Anr, range);
            assert!(
                (t.scene_cut * t.confidence - 0.88).abs() < 1e-5,
                "{range:?}"
            );
        }
    }

    #[test]
    fn shader_bytecode_cache_round_trips_and_rejects_corrupt_files() {
        let dir = std::env::temp_dir().join(format!("larp-anr-fg-cache-test-{}", std::process::id()));
        let path = dir.join("anr_fg_test.dxbc");
        let _ = std::fs::remove_dir_all(&dir);

        let mut fake_dxbc = vec![0u8; 40];
        fake_dxbc[0..4].copy_from_slice(b"DXBC");
        let len = fake_dxbc.len() as u32;
        fake_dxbc[24..28].copy_from_slice(&len.to_le_bytes());
        write_cached_bytecode(&path, &fake_dxbc);
        assert_eq!(read_cached_bytecode(&path).as_deref(), Some(fake_dxbc.as_slice()));

        // Truncated DXBC header length mismatch is rejected.
        std::fs::write(&path, &fake_dxbc[..36]).unwrap();
        assert_eq!(read_cached_bytecode(&path), None);

        // Wrong magic is rejected.
        std::fs::write(&path, b"NOPE\x00\x01\x02\x03").unwrap();
        assert_eq!(read_cached_bytecode(&path), None);

        let _ = std::fs::remove_dir_all(&dir);
    }
}

fn shader_cache_path(mode: Mode, source: &str) -> Option<std::path::PathBuf> {
    let base = std::env::var_os("LARP_CACHE_DIR")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("LOCALAPPDATA")
                .filter(|v| !v.is_empty())
                .map(|d| std::path::PathBuf::from(d).join("larp").join("cache"))
        })?;
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"anr_fg:cs_5_1:main:v1\n");
    hasher.update(source.as_bytes());
    let hash = hasher.finalize().to_hex();
    let tag = match mode {
        Mode::Anr => "anr",
        Mode::Lsfg => "lsfg",
    };
    Some(base.join("anr-fg").join(format!("anr_fg_{tag}_{}.dxbc", &hash[..16])))
}

fn read_cached_bytecode(path: &std::path::Path) -> Option<Vec<u8>> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() < 32 || !bytes.starts_with(b"DXBC") {
        return None;
    }
    let declared = u32::from_le_bytes(bytes[24..28].try_into().ok()?) as usize;
    (declared == bytes.len()).then_some(bytes)
}

fn write_cached_bytecode(path: &std::path::Path, bytes: &[u8]) {
    let Some(parent) = path.parent() else { return };
    if std::fs::create_dir_all(parent).is_err() {
        return;
    }
    let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
    if std::fs::write(&tmp, bytes).is_ok() {
        if std::fs::rename(&tmp, path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }
}
