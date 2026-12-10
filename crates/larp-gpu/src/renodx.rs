// Portions (the tonemapping and grading math) after clshortfuse/renodx, used under the MIT License:
//
// MIT License
//
// Copyright (c) 2025 Carlos Lopez Jr.
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! RenoDX-style tonemapping and grading of the final picture, one compute pass right before the present.
//!
//! Ported from Dekubi-Ally-X's `compose.rs` (GPL-3.0-or-later; its math after `clshortfuse/renodx`, MIT) onto larp.
//! `DEKUBI_RENODX` is `off` (the default: no pass, no allocation), `sdr` (graded and rolled off inside paper white) or
//! `hdr` (rolled off at `DEKUBI_RENODX_PEAK_NITS`, which needs the HDR10 swap chain of [`crate::hdr`]; without it the
//! pass is `sdr`). The pass runs on the back buffer after the picture and the interface planes are drawn
//! (`crate::host` present, and [`crate::dlssfg`]'s shows, so generated frames and the interface are graded once) and
//! before the layer's own panel. An HDR10 picture is decoded from PQ and encoded to PQ once, here.
//!
//! The pass copies the back buffer to a scratch texture, reads it and writes a second, then copies that back (swap
//! chain buffers have no unordered access); both scratch textures are made at the first frame, and made again for
//! another size or format. Nothing waits: the copies and the dispatch are on the caller's list, in queue order.
//!
//! Other `DEKUBI_RENODX_*` values, read once: `PEAK_NITS` 100..=2000 (unset: the display's peak, 203 if unknown), `GAMMA` (`srgb` or `0`: sRGB; else 2.2),
//! `EXPOSURE` -1..=1 EV (0), `CONTRAST` 0.5..=1.5 (1), `SATURATION` 0..=2 (1), `HIGHLIGHTS` 0.5..=1.5 (1),
//! `SHADOWS` 0.5..=1.5 (1).

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::host::transition;
use crate::mvfg::{make_resource, texture_desc, write_format};

const SOURCE: &str = include_str!("renodx.hlsl");

/// Tables of two descriptors (t0, u0) in our heap, used as a ring: each lasts until its list has run.
const TABLE: u32 = 2;
const TABLES: u32 = 64;
/// The constants' 32-bit values (`Constants` in the shader).
const CONSTANTS: u32 = 12;

/// What `DEKUBI_RENODX` asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Off,
    Sdr,
    Hdr,
}

impl Mode {
    /// `off` (or anything else), `sdr`, `hdr`; `1`, `on` and `renodrt`, the source's names for its tonemapper, are `hdr`.
    pub(crate) fn parse(raw: &str) -> Mode {
        match raw.trim().to_ascii_lowercase().as_str() {
            "sdr" => Mode::Sdr,
            "hdr" | "1" | "on" | "renodrt" => Mode::Hdr,
            _ => Mode::Off,
        }
    }
}

/// What runs, given what was asked for and whether the swap chain presents HDR10: `hdr` without an HDR10 swap chain
/// has nothing to show peak white on, so it is the `sdr` pass.
pub(crate) fn effective(asked: Mode, hdr10: bool) -> Mode {
    match asked {
        Mode::Hdr if !hdr10 => Mode::Sdr,
        other => other,
    }
}

/// `DEKUBI_RENODX_*`, parsed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Config {
    pub mode: Mode,
    pub peak_nits: f32,
    /// `PEAK_NITS` not set: `hdr` rolls off at the display's reported peak ([`crate::hdr::display_info`]).
    pub peak_auto: bool,
    pub gamma_22: bool,
    pub exposure: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub highlights: f32,
    pub shadows: f32,
}

impl Config {
    /// From `get`, which gives the value of a variable by name.
    pub(crate) fn parse(get: impl Fn(&str) -> Option<String>) -> Config {
        let number = |name: &str, default: f32, min: f32, max: f32| {
            get(name)
                .and_then(|s| s.trim().parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .unwrap_or(default)
                .clamp(min, max)
        };
        Config {
            mode: get("DEKUBI_RENODX").map_or(Mode::Off, |s| Mode::parse(&s)),
            peak_nits: number("DEKUBI_RENODX_PEAK_NITS", 203.0, 100.0, 2000.0),
            peak_auto: get("DEKUBI_RENODX_PEAK_NITS").is_none(),
            gamma_22: !get("DEKUBI_RENODX_GAMMA")
                .is_some_and(|s| matches!(s.trim().to_ascii_lowercase().as_str(), "srgb" | "0")),
            exposure: number("DEKUBI_RENODX_EXPOSURE", 0.0, -1.0, 1.0),
            contrast: number("DEKUBI_RENODX_CONTRAST", 1.0, 0.5, 1.5),
            saturation: number("DEKUBI_RENODX_SATURATION", 1.0, 0.0, 2.0),
            highlights: number("DEKUBI_RENODX_HIGHLIGHTS", 1.0, 0.5, 1.5),
            shadows: number("DEKUBI_RENODX_SHADOWS", 1.0, 0.5, 1.5),
        }
    }
}

fn config() -> &'static Config {
    static CONFIG: OnceLock<Config> = OnceLock::new();
    CONFIG.get_or_init(|| Config::parse(|name| std::env::var(name).ok()))
}

/// Whether the pass is asked for at all (one load once read): where it is not, nothing here runs or allocates.
#[inline]
pub(crate) fn active() -> bool {
    if config().mode == Mode::Off {
        return false;
    }
    // The pre-HUD tone mapping (`crate::tonemap`) already maps the scene: one tone mapper only.
    if crate::tonemap::wanted() {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::warn!("RenoDX pass skipped: the HDR tone mapping before the interface is on (LARP_HDR_TONEMAP / hdr_tonemap)")
        });
        return false;
    }
    true
}

/// The shader's flag bits.
const F_PQ: u32 = 1;
const F_GAMMA_22: u32 = 2;
const F_CLAMP: u32 = 4;

/// The shader's constants for `config` where `mode` runs; `hdr10`: the picture is PQ; `paper_white`: nits of 1.0 in it.
fn constants(
    config: &Config,
    mode: Mode,
    hdr10: bool,
    paper_white: f32,
    size: [u32; 2],
) -> Constants {
    let mut flags = 0;
    if hdr10 {
        flags |= F_PQ;
    }
    if config.gamma_22 {
        flags |= F_GAMMA_22;
    }
    if mode == Mode::Sdr {
        flags |= F_CLAMP;
    }
    // Peak white over reference white: paper white in HDR10, the source's 203 nits elsewhere; the `sdr` pass has no
    // headroom.
    let reference = if hdr10 { paper_white } else { 203.0 };
    let peak_ratio = if mode == Mode::Hdr {
        (config.peak_nits / reference).clamp(0.5, 10.0)
    } else {
        1.0
    };
    Constants {
        exposure_mul: config.exposure.exp2(),
        contrast: config.contrast,
        saturation: config.saturation,
        highlights: config.highlights,
        shadows: config.shadows,
        peak_ratio,
        paper_white,
        width: size[0],
        height: size[1],
        flags,
        pad: [0; 2],
    }
}

/// `Constants` in the shader.
#[repr(C)]
#[derive(Clone, Copy)]
struct Constants {
    exposure_mul: f32,
    contrast: f32,
    saturation: f32,
    highlights: f32,
    shadows: f32,
    peak_ratio: f32,
    paper_white: f32,
    width: u32,
    height: u32,
    flags: u32,
    pad: [u32; 2],
}
const _: () = assert!(size_of::<Constants>() == CONSTANTS as usize * 4);

/// Formats the pass grades: 8 and 10 bit unorm, whose values are display-encoded. (A float swap chain is scRGB.)
fn supported(format: DXGI_FORMAT) -> bool {
    matches!(
        format,
        DXGI_FORMAT_R8G8B8A8_UNORM
            | DXGI_FORMAT_R8G8B8A8_UNORM_SRGB
            | DXGI_FORMAT_B8G8R8A8_UNORM
            | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB
            | DXGI_FORMAT_R10G10B10A2_UNORM
    )
}

/// The typeless format of the family of `format`, so one resource can be copied to and from the back buffer and be
/// viewed without its sRGB curve.
fn family(format: DXGI_FORMAT) -> DXGI_FORMAT {
    match format {
        DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_R8G8B8A8_UNORM_SRGB => {
            DXGI_FORMAT_R8G8B8A8_TYPELESS
        }
        DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB => {
            DXGI_FORMAT_B8G8R8A8_TYPELESS
        }
        other => other,
    }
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

fn shared(device: &ID3D12Device) -> Result<&'static Shared, String> {
    static SHARED: OnceLock<Result<Shared, String>> = OnceLock::new();
    SHARED
        .get_or_init(|| Shared::new(device))
        .as_ref()
        .map_err(Clone::clone)
}

impl Shared {
    fn new(device: &ID3D12Device) -> Result<Shared, String> {
        let range = |kind, at| D3D12_DESCRIPTOR_RANGE {
            RangeType: kind,
            NumDescriptors: 1,
            BaseShaderRegister: 0,
            RegisterSpace: 0,
            OffsetInDescriptorsFromTableStart: at,
        };
        let ranges = [
            range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 0),
            range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, 1),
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
        let desc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: params.len() as u32,
            pParameters: params.as_ptr(),
            NumStaticSamplers: 0,
            pStaticSamplers: std::ptr::null(),
            Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
        };
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        let code = crate::host::compile(
            SOURCE,
            windows::core::s!("main"),
            windows::core::s!("cs_5_1"),
        )
        .map_err(|e| format!("its shader did not compile ({e})"))?;
        // SAFETY: the description points at the live parameters and ranges; the blob's bytes and the shader code are
        // used before they are dropped; plain heap creation and queries.
        unsafe {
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
            let pso: ID3D12PipelineState = device
                .CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&root),
                    CS: D3D12_SHADER_BYTECODE {
                        pShaderBytecode: code.as_ptr().cast(),
                        BytecodeLength: code.len(),
                    },
                    ..Default::default()
                })
                .map_err(|e| format!("its pipeline ({e})"))?;
            let views: ID3D12DescriptorHeap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: kind,
                    NumDescriptors: TABLE * TABLES,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })
                .map_err(|e| format!("its heap ({e})"))?;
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

/// The two scratch textures: a copy of the back buffer to read, and the graded picture to write, each resting in the
/// state every list leaves it in.
struct Scratch {
    key: ([u32; 2], i32),
    read: ID3D12Resource,
    write: ID3D12Resource,
}

const READ_REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
const WRITE_REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_COPY_SOURCE;

/// The current scratch textures, and those of earlier sizes, kept (a few) as lists already submitted may still use them.
static SCRATCH: Mutex<(Option<Scratch>, Vec<Scratch>)> = Mutex::new((None, Vec::new()));

fn scratch(
    size: [u32; 2],
    format: DXGI_FORMAT,
) -> Result<(ID3D12Resource, ID3D12Resource), String> {
    let mut slot = SCRATCH.lock().unwrap_or_else(|e| e.into_inner());
    let key = (size, format.0);
    if let Some(s) = slot.0.as_ref().filter(|s| s.key == key) {
        return Ok((s.read.clone(), s.write.clone()));
    }
    let typeless = family(format);
    let read = make_resource(
        &texture_desc(size, typeless, D3D12_RESOURCE_FLAG_NONE),
        READ_REST,
        "the picture to grade",
    )?;
    let write = make_resource(
        &texture_desc(size, typeless, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS),
        WRITE_REST,
        "the graded picture",
    )?;
    let made = (read.clone(), write.clone());
    if let Some(old) = slot.0.replace(Scratch { key, read, write }) {
        slot.1.push(old);
        if slot.1.len() > 4 {
            slot.1.remove(0);
        }
    }
    Ok(made)
}

static BROKEN: AtomicBool = AtomicBool::new(false);

/// Records the grading of `back`, the swap chain's buffer of `size` and `format`, on `list`: `back` in the state of a
/// copy's source on entry, in that of a copy's destination after. True: it ran (else `back` is as it was, and the
/// frame is shown ungraded; said once). Nothing happens, and nothing is made, unless [`active`].
pub(crate) fn record(
    list: &ID3D12GraphicsCommandList,
    back: &ID3D12Resource,
    format: DXGI_FORMAT,
    size: [u32; 2],
) -> bool {
    // Intel's swap chain (`crate::xefg`) makes its frames inside Present from ungraded inputs: grading only the
    // title's frames there would alternate graded and ungraded pictures, so RenoDX steps aside.
    if active() && crate::xefg::presents() {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::warn!(
                "RenoDX: off while XeSS frame generation presents (its frames cannot be graded)"
            )
        });
        return false;
    }
    if !active() || BROKEN.load(Relaxed) {
        return false;
    }
    let config = config();
    let hdr10 = crate::hdr::hdr_active();
    let mode = effective(config.mode, hdr10);
    let result = (|| {
        if !supported(format) {
            return Err(format!(
                "the swap chain's format {} is not graded",
                format.0
            ));
        }
        let host = crate::host::host().ok_or("no host device")?;
        let device = &host.device;
        let shared = shared(device)?;
        let (read, write) = scratch(size, format)?;
        let first = shared.next.fetch_add(1, Relaxed);
        let slot = first % TABLES * TABLE;
        let cpu = |at: u32| D3D12_CPU_DESCRIPTOR_HANDLE {
            ptr: shared.cpu + ((slot + at) * shared.step) as usize,
        };
        let raw = write_format(format);
        let srv = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: raw,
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
            Format: raw,
            ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_UAV {
                    MipSlice: 0,
                    PlaneSlice: 0,
                },
            },
        };
        let peak_nits = match crate::hdr::display_info() {
            Some([_, max, _]) if config.peak_auto => max.clamp(100.0, 2000.0),
            _ => config.peak_nits,
        };
        let c = constants(&Config { peak_nits, ..*config }, mode, hdr10, crate::hdr::paper_white(), size);
        // SAFETY: slots of our heap; live resources; an open list, `back` in the state of a copy's source; our
        // textures in their states of rest, which they are left in; the heap, root signature and pipeline live for the
        // run.
        unsafe {
            device.CreateShaderResourceView(&read, Some(&srv), cpu(0));
            device.CreateUnorderedAccessView(&write, None::<&ID3D12Resource>, Some(&uav), cpu(1));
            list.ResourceBarrier(&[transition(&read, READ_REST, D3D12_RESOURCE_STATE_COPY_DEST)]);
            list.CopyResource(&read, back);
            list.ResourceBarrier(&[
                transition(&read, D3D12_RESOURCE_STATE_COPY_DEST, READ_REST),
                transition(&write, WRITE_REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
            ]);
            list.SetDescriptorHeaps(&[Some(shared.views.clone())]);
            list.SetComputeRootSignature(&shared.root);
            list.SetPipelineState(&shared.pso);
            list.SetComputeRoot32BitConstants(0, CONSTANTS, (&c as *const Constants).cast(), 0);
            list.SetComputeRootDescriptorTable(
                1,
                D3D12_GPU_DESCRIPTOR_HANDLE {
                    ptr: shared.gpu + u64::from(slot * shared.step),
                },
            );
            list.Dispatch(size[0].div_ceil(8), size[1].div_ceil(8), 1);
            list.ResourceBarrier(&[
                transition(&write, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, WRITE_REST),
                transition(
                    back,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                ),
            ]);
            list.CopyResource(back, &write);
        }
        Ok::<_, String>(mode)
    })();
    match result {
        Ok(mode) => {
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Relaxed) {
                tracing::info!(
                    asked = ?config.mode,
                    ran = ?mode,
                    hdr10,
                    peak_nits = config.peak_nits,
                    format = format.0,
                    "RenoDX tonemapping on the final picture (first frame)"
                );
            }
            true
        }
        Err(why) => {
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Relaxed) {
                tracing::warn!("RenoDX tonemapping: {why}; frames are shown ungraded (said once)");
            }
            // A shader or device that failed once fails again; a format that is not graded may come back right.
            if supported(format) {
                BROKEN.store(true, Relaxed);
            }
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn parse(pairs: &[(&str, &str)]) -> Config {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        Config::parse(|name| map.get(name).cloned())
    }

    #[test]
    fn mode_parse() {
        assert_eq!(Mode::parse("sdr"), Mode::Sdr);
        assert_eq!(Mode::parse(" HDR "), Mode::Hdr);
        for v in ["1", "on", "renodrt"] {
            assert_eq!(Mode::parse(v), Mode::Hdr, "{v}");
        }
        for v in ["", "off", "0", "grade", "bogus"] {
            assert_eq!(Mode::parse(v), Mode::Off, "{v}");
        }
    }

    #[test]
    fn defaults_are_off_and_neutral() {
        let c = parse(&[]);
        assert_eq!(c.mode, Mode::Off);
        assert_eq!(
            (
                c.peak_nits,
                c.exposure,
                c.contrast,
                c.saturation,
                c.highlights,
                c.shadows
            ),
            (203.0, 0.0, 1.0, 1.0, 1.0, 1.0)
        );
        assert!(c.gamma_22);
        assert!(c.peak_auto, "no PEAK_NITS: the display's peak");
        assert!(!parse(&[("DEKUBI_RENODX_PEAK_NITS", "400")]).peak_auto);
    }

    #[test]
    fn every_value_is_clamped_and_junk_is_the_default() {
        let hi = parse(&[
            ("DEKUBI_RENODX_PEAK_NITS", "99999"),
            ("DEKUBI_RENODX_EXPOSURE", "5"),
            ("DEKUBI_RENODX_CONTRAST", "9"),
            ("DEKUBI_RENODX_SATURATION", "9"),
            ("DEKUBI_RENODX_HIGHLIGHTS", "9"),
            ("DEKUBI_RENODX_SHADOWS", "9"),
        ]);
        assert_eq!(
            (
                hi.peak_nits,
                hi.exposure,
                hi.contrast,
                hi.saturation,
                hi.highlights,
                hi.shadows
            ),
            (2000.0, 1.0, 1.5, 2.0, 1.5, 1.5)
        );
        let lo = parse(&[
            ("DEKUBI_RENODX_PEAK_NITS", "1"),
            ("DEKUBI_RENODX_EXPOSURE", "-5"),
            ("DEKUBI_RENODX_CONTRAST", "0"),
            ("DEKUBI_RENODX_SATURATION", "-1"),
            ("DEKUBI_RENODX_HIGHLIGHTS", "0"),
            ("DEKUBI_RENODX_SHADOWS", "0"),
        ]);
        assert_eq!(
            (
                lo.peak_nits,
                lo.exposure,
                lo.contrast,
                lo.saturation,
                lo.highlights,
                lo.shadows
            ),
            (100.0, -1.0, 0.5, 0.0, 0.5, 0.5)
        );
        let junk = parse(&[
            ("DEKUBI_RENODX_PEAK_NITS", "abc"),
            ("DEKUBI_RENODX_CONTRAST", "NaN"),
            ("DEKUBI_RENODX_SHADOWS", "inf"),
        ]);
        assert_eq!(
            (junk.peak_nits, junk.contrast, junk.shadows),
            (203.0, 1.0, 1.0)
        );
    }

    #[test]
    fn gamma_is_2_2_unless_srgb() {
        assert!(!parse(&[("DEKUBI_RENODX_GAMMA", "srgb")]).gamma_22);
        assert!(!parse(&[("DEKUBI_RENODX_GAMMA", " 0 ")]).gamma_22);
        assert!(parse(&[("DEKUBI_RENODX_GAMMA", "2.2")]).gamma_22);
        assert!(parse(&[("DEKUBI_RENODX_GAMMA", "x")]).gamma_22);
    }

    #[test]
    fn mode_follows_the_swap_chain() {
        assert_eq!(effective(Mode::Off, true), Mode::Off);
        assert_eq!(effective(Mode::Off, false), Mode::Off);
        assert_eq!(effective(Mode::Sdr, true), Mode::Sdr);
        assert_eq!(effective(Mode::Sdr, false), Mode::Sdr);
        assert_eq!(effective(Mode::Hdr, true), Mode::Hdr);
        // No HDR10 swap chain: nothing to show peak white on.
        assert_eq!(effective(Mode::Hdr, false), Mode::Sdr);
    }

    #[test]
    fn constants_encode_once_and_scale_the_peak() {
        let c = parse(&[
            ("DEKUBI_RENODX", "hdr"),
            ("DEKUBI_RENODX_PEAK_NITS", "1000"),
        ]);
        let hdr = constants(&c, Mode::Hdr, true, 200.0, [64, 32]);
        assert_eq!(hdr.flags, F_PQ | F_GAMMA_22);
        assert!((hdr.peak_ratio - 5.0).abs() < 1e-6);
        let sdr_in_pq = constants(&c, Mode::Sdr, true, 200.0, [64, 32]);
        assert_eq!(sdr_in_pq.flags, F_PQ | F_GAMMA_22 | F_CLAMP);
        assert_eq!(sdr_in_pq.peak_ratio, 1.0);
        let sdr = constants(&c, Mode::Sdr, false, 150.0, [64, 32]);
        assert_eq!(sdr.flags & F_PQ, 0);
        assert_eq!((sdr.width, sdr.height), (64, 32));
        // No HDR10: the source's 203 nits is the reference.
        let hdr_plain = constants(&c, Mode::Hdr, false, 150.0, [1, 1]);
        assert!((hdr_plain.peak_ratio - 1000.0 / 203.0).abs() < 1e-4);
    }

    #[test]
    fn only_display_encoded_unorm_formats_are_graded() {
        assert!(supported(DXGI_FORMAT_R8G8B8A8_UNORM));
        assert!(supported(DXGI_FORMAT_B8G8R8A8_UNORM_SRGB));
        assert!(supported(DXGI_FORMAT_R10G10B10A2_UNORM));
        assert!(!supported(DXGI_FORMAT_R16G16B16A16_FLOAT));
    }
}
