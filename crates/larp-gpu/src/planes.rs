//! The display planes of a present, drawn into the window's back buffer.
//!
//! The title hands the display one or two planes with each present
//! (`frame_end`): its back buffer, and, where its video settings ask for a
//! user interface of its own size (its Series S preset does), a second
//! back buffer that its HUD phase draws the whole interface into: start
//! screen, menus, map, HUD (`pass_rphase_hud_postfx_q`; with one plane it
//! draws the interface into a target of its own and lays that over its
//! back buffer itself). Each plane covers the whole screen (the placement
//! it passes is the constant 0, 0, 1, 1) whatever its size, and the
//! console's display lays them over each other.
//!
//! The window's back buffer has the first plane's resolution. Later planes
//! are sampled over the full buffer and blended in the order the title
//! gives them, so a 4K interface scales to a 1080p scene. The interface is
//! premultiplied by its alpha when drawn into its cleared target, so the
//! composition uses blend factors one and one minus source alpha.
//!
//! Not read in the title: the blend its own one-plane path uses for the
//! same picture, and the order under an HDR output mode, where `frame_end`
//! gives the interface first (the layer reports no such mode).

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

const SOURCE: &str = concat!(include_str!("transfer.hlsl"), r#"
Texture2D<float4> plane : register(t0);
SamplerState stretch : register(s0);
cbuffer Params : register(b0) {
    float paper_white_nits;
    uint flags;
    float reduction;
    uint filter_mode;
    float exposure_mul;
};
struct Corner {
    float4 at : SV_Position;
    float2 uv : TEXCOORD0;
};
Corner corner(uint i : SV_VertexID) {
    Corner c;
    c.uv = float2(float(i & 1), float(i >> 1)) * 2.0;
    c.at = float4(c.uv.x * 2.0 - 1.0, 1.0 - c.uv.y * 2.0, 0.0, 1.0);
    return c;
}
float luma(float3 c) {
    return dot(c, float3(0.2126, 0.7152, 0.0722));
}
float4 sample_texel(float2 uv, float2 tex_size) {
    return plane.Sample(stretch, clamp(uv, 0.5 / tex_size, 1.0 - 0.5 / tex_size));
}
float lanczos2_w(float x) {
    float ax = abs(x);
    if (ax >= 2.0) return 0.0;
    if (ax < 1e-4) return 1.0;
    float px = 3.14159265 * ax;
    return (sin(px) / px) * (sin(px * 0.5) / (px * 0.5));
}
float catmull_w(float x) {
    float ax = abs(x);
    if (ax < 1.0) return (1.5 * ax - 2.5) * ax * ax + 1.0;
    if (ax < 2.0) return ((-0.5 * ax + 2.5) * ax - 4.0) * ax + 2.0;
    return 0.0;
}
float mitchell_w(float x) {
    float ax = abs(x);
    if (ax < 1.0) return ((7.0 * ax - 12.0) * ax * ax + 5.3333333) / 6.0;
    if (ax < 2.0) return (((-2.3333333 * ax + 12.0) * ax - 20.0) * ax + 10.6666667) / 6.0;
    return 0.0;
}
float4 sample_4x4(float2 uv, float2 tex_size, uint kind) {
    float2 pos = uv * tex_size - 0.5;
    float2 base = floor(pos);
    float2 f = pos - base;
    float2 inv = 1.0 / tex_size;
    float4 acc = 0.0;
    float wsum = 0.0;
    [unroll]
    for (int y = -1; y <= 2; ++y) {
        float dy = float(y) - f.y;
        float wy = (kind == 0u) ? catmull_w(dy) : ((kind == 1u) ? lanczos2_w(dy) : mitchell_w(dy));
        [unroll]
        for (int x = -1; x <= 2; ++x) {
            float dx = float(x) - f.x;
            float wx = (kind == 0u) ? catmull_w(dx) : ((kind == 1u) ? lanczos2_w(dx) : mitchell_w(dx));
            float w = wx * wy;
            float2 suv = (base + float2(float(x), float(y)) + 0.5) * inv;
            acc += sample_texel(suv, tex_size) * w;
            wsum += w;
        }
    }
    return max(acc / max(wsum, 1e-5), 0.0);
}
float4 rcas_pass(float2 uv, float2 inv, float strength) {
    float4 c = plane.Sample(stretch, uv);
    float3 n = plane.Sample(stretch, uv + float2(0.0, -inv.y)).rgb;
    float3 s = plane.Sample(stretch, uv + float2(0.0,  inv.y)).rgb;
    float3 w = plane.Sample(stretch, uv + float2(-inv.x, 0.0)).rgb;
    float3 e = plane.Sample(stretch, uv + float2( inv.x, 0.0)).rgb;
    float lc = luma(c.rgb);
    float mn = min(lc, min(min(luma(n), luma(s)), min(luma(w), luma(e))));
    float mx = max(lc, max(max(luma(n), luma(s)), max(luma(w), luma(e))));
    float hit_min = mn / max(4.0 * mx, 1e-4);
    float hit_max = (1.0 - mx) / max(4.0 * mn - 4.0, -1e-4);
    float lobe = clamp(max(-hit_min, hit_max), -0.1875, 0.0) * strength;
    float3 sh = (c.rgb + lobe * (n + s + w + e)) / (1.0 + 4.0 * lobe);
    float3 min_c = min(c.rgb, min(min(n, s), min(w, e)));
    float3 max_c = max(c.rgb, max(max(n, s), max(w, e)));
    return float4(clamp(sh, max(min_c - 0.02, 0.0), max_c + 0.02), c.a);
}
float4 filter_plane(float2 uv) {
    if (filter_mode == 0u) {
        return plane.Sample(stretch, uv);
    }
    uint tw, th;
    plane.GetDimensions(tw, th);
    float2 tex_size = max(float2(float(tw), float(th)), float2(1.0, 1.0));
    float2 inv = 1.0 / tex_size;
    if (filter_mode == 1u) {
        // Nearest
        float2 nuv = (floor(uv * tex_size) + 0.5) * inv;
        return plane.Sample(stretch, nuv);
    }
    if (filter_mode == 2u) {
        // Bicubic (Catmull-Rom)
        return sample_4x4(uv, tex_size, 0u);
    }
    if (filter_mode == 3u) {
        // 3x3 Gaussian
        float4 c = plane.Sample(stretch, uv) * 4.0;
        c += (plane.Sample(stretch, uv + float2(inv.x, 0.0)) + plane.Sample(stretch, uv - float2(inv.x, 0.0)) +
              plane.Sample(stretch, uv + float2(0.0, inv.y)) + plane.Sample(stretch, uv - float2(0.0, inv.y))) * 2.0;
        c += plane.Sample(stretch, uv + float2(inv.x, inv.y)) + plane.Sample(stretch, uv + float2(-inv.x, inv.y)) +
             plane.Sample(stretch, uv + float2(inv.x, -inv.y)) + plane.Sample(stretch, uv + float2(-inv.x, -inv.y));
        return c * (1.0 / 16.0);
    }
    if (filter_mode == 6u) {
        // Lanczos2
        return sample_4x4(uv, tex_size, 1u);
    }
    if (filter_mode == 7u) {
        // Spline1 (Mitchell-Netravali)
        return sample_4x4(uv, tex_size, 2u);
    }
    if (filter_mode == 8u) {
        // Area (box/pixel-area average)
        float2 d = fwidth(uv) * 0.25;
        return 0.25 * (plane.Sample(stretch, uv + float2(-d.x, -d.y)) +
                       plane.Sample(stretch, uv + float2( d.x, -d.y)) +
                       plane.Sample(stretch, uv + float2(-d.x,  d.y)) +
                       plane.Sample(stretch, uv + float2( d.x,  d.y)));
    }
    if (filter_mode == 10u) {
        // RCAS
        return rcas_pass(uv, inv, 0.85);
    }
    if (filter_mode == 11u) {
        // CAS
        return rcas_pass(uv, inv, 0.55);
    }
    if (filter_mode == 12u) {
        // Hermite
        float2 p = uv * tex_size - 0.5;
        float2 f = frac(p);
        float2 h = f * f * (3.0 - 2.0 * f);
        return plane.Sample(stretch, (floor(p) + h + 0.5) * inv);
    }
    if (filter_mode == 14u) {
        // Jinc (radial EWA approximation)
        float2 pos = uv * tex_size - 0.5;
        float2 base = floor(pos);
        float2 f = pos - base;
        float4 acc = 0.0;
        float wsum = 0.0;
        [unroll]
        for (int y = -1; y <= 2; ++y) {
            [unroll]
            for (int x = -1; x <= 2; ++x) {
                float r = length(float2(float(x), float(y)) - f);
                float w = lanczos2_w(r);
                acc += sample_texel((base + float2(float(x), float(y)) + 0.5) * inv, tex_size) * w;
                wsum += w;
            }
        }
        return max(acc / max(wsum, 1e-5), 0.0);
    }
    if (filter_mode == 4u || filter_mode == 9u || filter_mode == 13u) {
        // Edge-preserving contour filters (ScaleFX / MMPX / xBRZ style)
        float4 c = plane.Sample(stretch, uv);
        float3 nw = plane.Sample(stretch, uv + float2(-inv.x, -inv.y)).rgb;
        float3 ne = plane.Sample(stretch, uv + float2( inv.x, -inv.y)).rgb;
        float3 sw = plane.Sample(stretch, uv + float2(-inv.x,  inv.y)).rgb;
        float3 se = plane.Sample(stretch, uv + float2( inv.x,  inv.y)).rgb;
        float d1 = abs(luma(nw) - luma(se));
        float d2 = abs(luma(ne) - luma(sw));
        float3 diag = (d1 < d2) ? (0.5 * (nw + se)) : (0.5 * (ne + sw));
        float blend = saturate(abs(d1 - d2) * 3.0) * 0.35;
        return float4(lerp(c.rgb, diag, blend), c.a);
    }
    // 5 = FSR 1 (edge-adaptive Lanczos + RCAS), 15 = Dekubi spatial (anisotropic Lanczos + crisp RCAS)
    float4 base_col = sample_4x4(uv, tex_size, 1u);
    float4 sharp_col = rcas_pass(uv, inv, (filter_mode == 15u) ? 0.75 : 0.60);
    return float4(lerp(base_col.rgb, sharp_col.rgb, 0.55), base_col.a);
}
float4 corrected(float4 col, bool wanted) {
    if (wanted) {
        bool hdr = (flags & 1u) != 0u;
        bool srgb_view = (flags & 4u) != 0u;
        float3 rgb = hdr ? pq_to_nits(col.rgb) : (srgb_view ? col.rgb : srgb_to_linear(col.rgb));
        // Only neutralise the excess shared by red and green. Limit the
        // blue lift to 30% of its light so saturated yellows stay yellow.
        float lift = reduction * clamp(min(rgb.r, rgb.g) - rgb.b, 0.0, 0.30 * rgb.b);
        // Subtract the added luminance in BT.2020 or BT.709, respectively.
        rgb += lift * (float3(0.0, 0.0, 1.0) - (hdr ? 0.0593 : 0.0722));
        rgb *= exposure_mul;
        if (lift > 0.0 || srgb_view || exposure_mul != 1.0)
            col.rgb = hdr ? nits_to_pq(rgb) : linear_to_srgb(rgb);
    }
    return col;
}
float4 correct_scene(Corner c) : SV_Target {
    return corrected(plane.Sample(stretch, c.uv), reduction > 0.0 || exposure_mul != 1.0);
}
float4 filtered_scene(Corner c) : SV_Target {
    return corrected(filter_plane(c.uv), true);
}
float4 texel(Corner c) : SV_Target {
    float4 col = plane.Sample(stretch, c.uv);
    // flags & 2: SDR UI plane over HDR10 PQ back buffer (un-premultiply before sRGB->PQ, then re-premultiply)
    if ((flags & 2u) != 0u) {
        float alpha = saturate(col.a);
        float3 straight = col.rgb / max(alpha, 1e-4);
        float3 lin709 = pow(saturate(straight), 2.2);
        float3 lin2020 = float3(
            0.6274039 * lin709.r + 0.3292830 * lin709.g + 0.0433131 * lin709.b,
            0.0690973 * lin709.r + 0.9195404 * lin709.g + 0.0113623 * lin709.b,
            0.0163914 * lin709.r + 0.0880133 * lin709.g + 0.8955953 * lin709.b
        );
        col.rgb = nits_to_pq(lin2020 * paper_white_nits) * alpha;
        col.a = alpha;
    }
    return col;
}
"#);

/// Window scaling filter mode (`DEKUBI_WINDOW_FILTER`, 0..=15; 0 = Bilinear default).
static WINDOW_FILTER: AtomicU32 = AtomicU32::new(u32::MAX);

pub fn parse_window_filter(raw: &str) -> Option<u32> {
    let s = raw.trim().to_ascii_lowercase();
    if let Ok(n) = s.parse::<u32>() {
        return (n <= 15).then_some(n);
    }
    match s.as_str() {
        "bilinear" | "off" | "default" => Some(0),
        "nearest" | "point" => Some(1),
        "bicubic" | "catmull" => Some(2),
        "gaussian" => Some(3),
        "scalefx" => Some(4),
        "fsr1" | "fsr" | "easu" => Some(5),
        "lanczos" | "lanczos2" => Some(6),
        "spline1" | "mitchell" => Some(7),
        "area" | "box" => Some(8),
        "mmpx" => Some(9),
        "rcas" => Some(10),
        "cas" => Some(11),
        "hermite" => Some(12),
        "xbrz" => Some(13),
        "jinc" | "ewa" => Some(14),
        "dekubi-spatial" | "dekubi" | "spatial" => Some(15),
        _ => None,
    }
}

pub fn ask_window_filter(mode: u32) {
    WINDOW_FILTER.store(mode.min(15), Ordering::Relaxed);
}

pub fn window_filter() -> u32 {
    let v = WINDOW_FILTER.load(Ordering::Relaxed);
    if v != u32::MAX {
        return v;
    }
    let init = std::env::var("DEKUBI_WINDOW_FILTER")
        .ok()
        .and_then(|s| parse_window_filter(&s))
        .unwrap_or(0);
    let _ = WINDOW_FILTER.compare_exchange(u32::MAX, init, Ordering::Relaxed, Ordering::Relaxed);
    init
}

pub fn window_filter_status() -> String {
    const NAMES: [&str; 16] = [
        "Bilinear",
        "Nearest",
        "Bicubic",
        "Gaussian",
        "ScaleFX",
        "FSR 1",
        "Lanczos",
        "Spline1",
        "Area",
        "MMPX",
        "RCAS",
        "CAS",
        "Hermite",
        "xBRZ",
        "Jinc",
        "Dekubi spatial",
    ];
    let mode = window_filter() as usize;
    if mode == 0 {
        String::new()
    } else {
        format!("Active: {} (live).", NAMES.get(mode).copied().unwrap_or("Custom"))
    }
}

/// Views of planes, in a heap of ours used as a ring: a view lasts until
/// its list has run, and a present records one for each plane it draws.
const VIEWS: u32 = 64;

/// What the planes are drawn with: the heap of their views, the root
/// signature, and a pipeline for each back buffer format and pass kind
/// (`None`: the host refused).
struct Pass {
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
    next: AtomicU32,
    root: ID3D12RootSignature,
    made: Mutex<Vec<(i32, PassKind, Option<ID3D12PipelineState>)>>,
}

// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Pass {}
// SAFETY: as above.
unsafe impl Sync for Pass {}

fn pass(device: &ID3D12Device) -> Option<&'static Pass> {
    static PASS: OnceLock<Option<Pass>> = OnceLock::new();
    PASS.get_or_init(|| match Pass::new(device) {
        Ok(pass) => Some(pass),
        Err(e) => {
            tracing::warn!(error = %e, "present planes: nothing to draw them with, only the first is shown, if it has the window's size");
            None
        }
    })
    .as_ref()
}

impl Pass {
    fn new(device: &ID3D12Device) -> windows::core::Result<Pass> {
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        let range = D3D12_DESCRIPTOR_RANGE {
            RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
            NumDescriptors: 1,
            BaseShaderRegister: 0,
            RegisterSpace: 0,
            OffsetInDescriptorsFromTableStart: D3D12_DESCRIPTOR_RANGE_OFFSET_APPEND,
        };
        let params = [
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE { NumDescriptorRanges: 1, pDescriptorRanges: &range },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            },
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    Constants: D3D12_ROOT_CONSTANTS {
                        ShaderRegister: 0,
                        RegisterSpace: 0,
                        Num32BitValues: 5,
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            },
        ];
        let sampler = D3D12_STATIC_SAMPLER_DESC {
            Filter: D3D12_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            ComparisonFunc: D3D12_COMPARISON_FUNC_NEVER,
            MaxLOD: f32::MAX,
            ShaderRegister: 0,
            RegisterSpace: 0,
            ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            ..Default::default()
        };
        let desc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: params.len() as u32,
            pParameters: params.as_ptr(),
            NumStaticSamplers: 1,
            pStaticSamplers: &sampler,
            Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
        };
        // SAFETY: the description points at the live parameter, range and
        // sampler; the blob's bytes are used before it is dropped; plain
        // heap creation and queries.
        unsafe {
            let mut blob: Option<windows::Win32::Graphics::Direct3D::ID3DBlob> = None;
            D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)?;
            let blob = blob.ok_or_else(windows::core::Error::empty)?;
            let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
            let root: ID3D12RootSignature = device.CreateRootSignature(0, bytes)?;
            let views: ID3D12DescriptorHeap = device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: kind,
                NumDescriptors: VIEWS,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })?;
            Ok(Pass {
                cpu: views.GetCPUDescriptorHandleForHeapStart().ptr,
                gpu: views.GetGPUDescriptorHandleForHeapStart().ptr,
                step: device.GetDescriptorHandleIncrementSize(kind),
                views,
                next: AtomicU32::new(0),
                root,
                made: Mutex::default(),
            })
        }
    }

    /// Pipeline for the target format and the layer being drawn.
    fn pipeline(&self, device: &ID3D12Device, format: DXGI_FORMAT, kind: PassKind) -> Option<ID3D12PipelineState> {
        let mut made = self.made.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, _, pipeline)) = made.iter().find(|m| (m.0, m.1) == (format.0, kind)) {
            return pipeline.clone();
        }
        let pipeline = match self.make(device, format, kind) {
            Ok(pipeline) => Some(pipeline),
            Err(e) => {
                tracing::warn!(error = %e, format = format.0, ?kind, "present planes: no pipeline to draw one, it is not shown");
                None
            }
        };
        made.push((format.0, kind, pipeline.clone()));
        pipeline
    }

    fn make(&self, device: &ID3D12Device, format: DXGI_FORMAT, kind: PassKind) -> windows::core::Result<ID3D12PipelineState> {
        use windows::core::s;
        let vs = crate::host::compile(SOURCE, s!("corner"), s!("vs_5_1"))?;
        // The regular scene and UI shaders contain no correction math or branch.
        let entry = match kind {
            PassKind::Corrected => s!("correct_scene"),
            PassKind::Filtered => s!("filtered_scene"),
            PassKind::Scene | PassKind::Overlay => s!("texel"),
        };
        let ps = crate::host::compile(SOURCE, entry, s!("ps_5_1"))?;
        let blend = kind == PassKind::Overlay;
        let code = |bytes: &[u8]| D3D12_SHADER_BYTECODE { pShaderBytecode: bytes.as_ptr().cast(), BytecodeLength: bytes.len() };
        let mut blending = D3D12_BLEND_DESC::default();
        blending.RenderTarget[0] = D3D12_RENDER_TARGET_BLEND_DESC {
            BlendEnable: blend.into(),
            SrcBlend: D3D12_BLEND_ONE,
            DestBlend: D3D12_BLEND_INV_SRC_ALPHA,
            BlendOp: D3D12_BLEND_OP_ADD,
            SrcBlendAlpha: D3D12_BLEND_ONE,
            DestBlendAlpha: D3D12_BLEND_INV_SRC_ALPHA,
            BlendOpAlpha: D3D12_BLEND_OP_ADD,
            LogicOp: D3D12_LOGIC_OP_NOOP,
            RenderTargetWriteMask: D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8,
            ..Default::default()
        };
        let mut targets = [DXGI_FORMAT_UNKNOWN; 8];
        targets[0] = format;
        // SAFETY: the description points at live data through the call.
        unsafe {
            let desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&self.root),
                VS: code(&vs[..]),
                PS: code(&ps[..]),
                BlendState: blending,
                SampleMask: u32::MAX,
                RasterizerState: D3D12_RASTERIZER_DESC {
                    FillMode: D3D12_FILL_MODE_SOLID,
                    CullMode: D3D12_CULL_MODE_NONE,
                    DepthClipEnable: true.into(),
                    ..Default::default()
                },
                PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
                NumRenderTargets: 1,
                RTVFormats: targets,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                ..Default::default()
            };
            device.CreateGraphicsPipelineState(&desc)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PassKind {
    Scene,
    Overlay,
    Corrected,
    Filtered,
}

impl Layer {
    fn kind(&self) -> PassKind {
        match self {
            Self::Scene => PassKind::Scene,
            Self::Overlay => PassKind::Overlay,
            Self::Corrected(_) => PassKind::Corrected,
            Self::Filtered(..) => PassKind::Filtered,
        }
    }
}

pub(crate) enum Layer {
    Scene,
    Overlay,
    Corrected(f32),
    /// A window filter's mode, with the colour correction's strength.
    Filtered(u32, f32),
}

/// The presenter can keep the original size if resampling is unavailable.
/// Both the pass and each pipeline result are cached for this device.
pub(crate) fn scene_ready(host: &crate::host::Host, format: DXGI_FORMAT) -> bool {
    pass(&host.device).and_then(|pass| pass.pipeline(&host.device, format, PassKind::Scene)).is_some()
}

/// Records into `list`, a list of the layer's own, the draw of `plane`
/// over all of `back`: `back` a render target of `size` and `format`,
/// `plane` readable by pixel shaders and viewed as `viewed`; overlays blend
/// over what `back` holds, scenes replace it. The draw sets the list's
/// descriptor heap, root signature, pipeline, target, viewport, scissor
/// and topology and puts none of them back. False if nothing was drawn.
pub(crate) fn record(
    host: &crate::host::Host,
    list: &ID3D12GraphicsCommandList,
    back: &ID3D12Resource,
    size: [u32; 2],
    format: DXGI_FORMAT,
    plane: &ID3D12Resource,
    viewed: DXGI_FORMAT,
    layer: Layer,
) -> bool {
    record_fitted(host, list, back, size, format, plane, viewed, layer, None)
}

pub fn picture_norm(x: i32, y: i32, client: (i32, i32)) -> [f32; 2] {
    crate::host::picture_norm(x, y, client)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn record_fitted(
    host: &crate::host::Host,
    list: &ID3D12GraphicsCommandList,
    back: &ID3D12Resource,
    size: [u32; 2],
    format: DXGI_FORMAT,
    plane: &ID3D12Resource,
    viewed: DXGI_FORMAT,
    layer: Layer,
    fit: Option<D3D12_VIEWPORT>,
) -> bool {
    let Some(pass) = pass(&host.device) else { return false };
    let Some(pipeline) = pass.pipeline(&host.device, format, layer.kind()) else { return false };
    draw(pass, &host.device, list, &pipeline, host.rtv(0, Some(back), None), size, plane, viewed, layer, crate::hdr::hdr_active(), fit);
    true
}

fn draw(
    pass: &Pass,
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    pipeline: &ID3D12PipelineState,
    target: D3D12_CPU_DESCRIPTOR_HANDLE,
    size: [u32; 2],
    plane: &ID3D12Resource,
    viewed: DXGI_FORMAT,
    layer: Layer,
    hdr: bool,
    fit: Option<D3D12_VIEWPORT>,
) {
    let slot = pass.next.fetch_add(1, Ordering::Relaxed) % VIEWS;
    let view = D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: viewed,
        ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Texture2D: D3D12_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1, ..Default::default() },
        },
    };
    let cpu = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: pass.cpu + (slot * pass.step) as usize };
    let gpu = D3D12_GPU_DESCRIPTOR_HANDLE { ptr: pass.gpu + u64::from(slot * pass.step) };
    // SAFETY: an open list; a slot of our heap; live resources and objects
    // (the pass's own live as long as the process).
    unsafe {
        device.CreateShaderResourceView(plane, Some(&view), cpu);
        crate::shows::wrote(cpu, Some(plane), "as a pass's view of a plane");
        list.SetDescriptorHeaps(&[Some(pass.views.clone())]);
        list.SetGraphicsRootSignature(&pass.root);
        list.SetPipelineState(pipeline);
        list.SetGraphicsRootDescriptorTable(0, gpu);
        let blend = matches!(layer, Layer::Overlay);
        let mut flags: u32 = if hdr && blend {
            2
        } else if hdr {
            1
        } else {
            0
        };
        let filter_mode = if let Layer::Filtered(mode, _) = layer { mode } else { 0 };
        let reduction = if let Layer::Corrected(strength) | Layer::Filtered(_, strength) = layer {
            if matches!(
                viewed,
                DXGI_FORMAT_R8G8B8A8_UNORM_SRGB | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB
            ) {
                flags |= 4;
            }
            strength
        } else {
            0.0
        };
        let exposure_mul = if matches!(layer, Layer::Corrected(_) | Layer::Filtered(..)) {
            crate::color_filter::exposure().exp2()
        } else {
            1.0
        };
        let constants = [
            crate::hdr::paper_white().to_bits(),
            flags,
            reduction.to_bits(),
            filter_mode,
            exposure_mul.to_bits(),
        ];
        list.SetGraphicsRoot32BitConstants(1, constants.len() as u32, constants.as_ptr().cast(), 0);
        list.OMSetRenderTargets(1, Some(&target), false, None);
        if !blend && fit.is_some() {
            list.ClearRenderTargetView(target, &[0.0, 0.0, 0.0, 1.0], None);
        }
        let mut viewport = fit.unwrap_or(D3D12_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: size[0] as f32,
            Height: size[1] as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        });
        if blend && crate::hud_layout::projecting() {
            let desc = plane.GetDesc();
            viewport = crate::hud_layout::project_interface(viewport, (desc.Width, desc.Height));
        }
        list.RSSetViewports(&[viewport]);
        list.RSSetScissorRects(&[RECT {
            left: 0,
            top: 0,
            right: size[0] as i32,
            bottom: size[1] as i32,
        }]);
        list.IASetPrimitiveTopology(windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY(
            4,
        ));
        list.DrawInstanced(3, 1, 0, 0);
    }
}

#[cfg(all(test, windows))]
#[test]
fn color_filter_and_overlay_shader_compiles() {
    use windows::core::s;
    crate::host::compile(SOURCE, s!("corner"), s!("vs_5_1")).unwrap();
    crate::host::compile(SOURCE, s!("texel"), s!("ps_5_1")).unwrap();
    crate::host::compile(SOURCE, s!("correct_scene"), s!("ps_5_1")).unwrap();
    crate::host::compile(SOURCE, s!("filtered_scene"), s!("ps_5_1")).unwrap();
    for (name, mode) in [("dekubi-spatial", 15), ("lanczos", 6), ("fsr1", 5), ("bilinear", 0), ("10", 10)] {
        assert_eq!(parse_window_filter(name), Some(mode));
    }
    assert_eq!(parse_window_filter("16"), None);
}

#[cfg(all(test, windows))]
mod tests;
