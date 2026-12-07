//! Native D3D12 optical-flow frame generation for Dekubi X:
//! - **ANR-FG** (`DEKUBI_ANR_FG=anr`): Apex Neural / Bidirectional Optical-Flow
//!   D3D12 interpolation with 2-level coarse-to-fine block matching, occlusion
//!   rejection, HUD/static-pixel preservation, and scene-cut detection.
//! - **LSFG** (`DEKUBI_ANR_FG=lsfg`): Lossless-style fast single-pass dense
//!   optical-flow D3D12 interpolation with adaptive luminance sharpening,
//!   tuned for minimal GPU overhead on handhelds and 8 GB cards.
//!
//! Works on any Direct3D 12 GPU (NVIDIA, AMD, Intel) with no external DLLs.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::{DXGI_PRESENT, DXGI_PRESENT_ALLOW_TEARING, IDXGISwapChain3};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};
use windows::core::Interface;

use crate::host::{Host, transition};

/// Active native D3D12 optical-flow frame generation backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Apex Neural / Bidirectional Optical-Flow D3D12 (`DEKUBI_ANR_FG=anr`).
    Anr,
    /// Lossless-style Fast Optical-Flow D3D12 (`DEKUBI_ANR_FG=lsfg`).
    Lsfg,
}

impl Mode {
    pub fn from_env() -> Option<Self> {
        let raw = std::env::var("DEKUBI_ANR_FG").ok()?;
        match raw.trim().to_ascii_lowercase().as_str() {
            "anr" | "anr-fg" | "anrfg" => Some(Self::Anr),
            "lsfg" | "lossless" => Some(Self::Lsfg),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Anr => "ANR-FG",
            Self::Lsfg => "LSFG",
        }
    }

    fn entry(self) -> &'static str {
        match self {
            Self::Anr => "ps_anr",
            Self::Lsfg => "ps_lsfg",
        }
    }
}

/// Requested frame generation multiplier (`DEKUBI_ANR_FG_X`, clamped to `2..=4`).
pub fn multiplier_from_env() -> u32 {
    std::env::var("DEKUBI_ANR_FG_X")
        .ok()
        .and_then(|v| v.trim().parse::<u32>().ok())
        .map(|n| n.clamp(2, 4))
        .unwrap_or(2)
}

/// Whether ANR-FG or LSFG is active for this run (cached from env).
pub fn active_config() -> Option<(Mode, u32)> {
    static CFG: OnceLock<Option<(Mode, u32)>> = OnceLock::new();
    *CFG.get_or_init(|| Mode::from_env().map(|m| (m, multiplier_from_env())))
}

/// Notice line for the startup banner when ANR-FG or LSFG is active.
pub fn notice() -> Option<String> {
    let (mode, x) = active_config()?;
    Some(format!(
        "Frame generation: {} {x}x (native D3D12 optical-flow, vendor-agnostic)",
        mode.label()
    ))
}

const HLSL_SOURCE: &str = r#"
#define RS "RootFlags(0), RootConstants(num32BitConstants=4, b0), DescriptorTable(SRV(t0, numDescriptors=2), visibility=SHADER_VISIBILITY_PIXEL), StaticSampler(s0, filter=FILTER_MIN_MAG_LINEAR_MIP_POINT, addressU=TEXTURE_ADDRESS_CLAMP, addressV=TEXTURE_ADDRESS_CLAMP, addressW=TEXTURE_ADDRESS_CLAMP, visibility=SHADER_VISIBILITY_PIXEL)"

cbuffer Params : register(b0) {
    float alpha;
    float invW;
    float invH;
    float sharpness;
};

Texture2D<float4> prevTex : register(t0);
Texture2D<float4> currTex : register(t1);
SamplerState lin : register(s0);

struct VSOut {
    float4 pos : SV_Position;
    float2 uv  : TEXCOORD0;
};

[RootSignature(RS)]
VSOut vs(uint id : SV_VertexID) {
    VSOut o;
    o.uv  = float2((id << 1) & 2, id & 2);
    o.pos = float4(o.uv * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    return o;
}

float luma(float3 c) {
    return dot(c, float3(0.299, 0.587, 0.114));
}

// 3x3 cross SAD between prevTex at uv0 and currTex at uv1.
float blockSad(float2 uv0, float2 uv1, float2 stepPx) {
    float2 dx = float2(stepPx.x, 0.0);
    float2 dy = float2(0.0, stepPx.y);
    float err = 0.0;
    err += abs(luma(prevTex.SampleLevel(lin, uv0, 0).rgb)      - luma(currTex.SampleLevel(lin, uv1, 0).rgb));
    err += abs(luma(prevTex.SampleLevel(lin, uv0 + dx, 0).rgb) - luma(currTex.SampleLevel(lin, uv1 + dx, 0).rgb));
    err += abs(luma(prevTex.SampleLevel(lin, uv0 - dx, 0).rgb) - luma(currTex.SampleLevel(lin, uv1 - dx, 0).rgb));
    err += abs(luma(prevTex.SampleLevel(lin, uv0 + dy, 0).rgb) - luma(currTex.SampleLevel(lin, uv1 + dy, 0).rgb));
    err += abs(luma(prevTex.SampleLevel(lin, uv0 - dy, 0).rgb) - luma(currTex.SampleLevel(lin, uv1 - dy, 0).rgb));
    return err * 0.2;
}

// ANR-FG: 2-level coarse-to-fine bidirectional optical-flow with occlusion & HUD preservation.
[RootSignature(RS)]
float4 ps_anr(VSOut i) : SV_Target {
    float2 px = float2(invW, invH);
    float3 c0 = prevTex.SampleLevel(lin, i.uv, 0).rgb;
    float3 c1 = currTex.SampleLevel(lin, i.uv, 0).rgb;

    // Static / HUD pixel fast-path: crisp zero-ghosting preservation.
    float staticDiff = dot(abs(c1 - c0), float3(0.333, 0.333, 0.333));
    if (staticDiff < 0.008) {
        return float4(lerp(c0, c1, alpha), 1.0);
    }

    // Coarse search (+/- 8 px, 9-tap diamond/grid).
    float2 bestMv = float2(0.0, 0.0);
    float bestErr = blockSad(i.uv, i.uv, px * 2.0);
    static const float2 coarse[8] = {
        float2(-8, 0), float2(8, 0), float2(0, -8), float2(0, 8),
        float2(-6, -6), float2(6, -6), float2(-6, 6), float2(6, 6)
    };
    [unroll]
    for (int k = 0; k < 8; k++) {
        float2 mv = coarse[k] * px;
        float e = blockSad(i.uv - mv * 0.5, i.uv + mv * 0.5, px * 2.0);
        if (e < bestErr) {
            bestErr = e;
            bestMv = mv;
        }
    }

    // Fine refinement (+/- 2 px around coarse best).
    static const float2 fine[8] = {
        float2(-2, 0), float2(2, 0), float2(0, -2), float2(0, 2),
        float2(-2, -2), float2(2, -2), float2(-2, 2), float2(2, 2)
    };
    [unroll]
    for (int f = 0; f < 8; f++) {
        float2 mv = bestMv + fine[f] * px;
        float e = blockSad(i.uv - mv * 0.5, i.uv + mv * 0.5, px);
        if (e < bestErr) {
            bestErr = e;
            bestMv = mv;
        }
    }

    // Scene cut or severe occlusion: fall back to clean current frame to avoid smearing.
    if (bestErr > 0.22) {
        return float4(lerp(c0, c1, smoothstep(0.15, 0.85, alpha)), 1.0);
    }

    float2 uvPrev = saturate(i.uv - bestMv * alpha);
    float2 uvCurr = saturate(i.uv + bestMv * (1.0 - alpha));
    float3 sPrev = prevTex.SampleLevel(lin, uvPrev, 0).rgb;
    float3 sCurr = currTex.SampleLevel(lin, uvCurr, 0).rgb;

    // Occlusion-aware confidence blend.
    float matchConf = saturate(1.0 - bestErr * 4.0);
    float3 warped = lerp(sPrev, sCurr, alpha);
    float3 linearBlend = lerp(c0, c1, alpha);
    float3 outCol = lerp(linearBlend, warped, matchConf);
    return float4(outCol, 1.0);
}

// LSFG: Fast single-pass dense optical-flow warp + luminance-preserving adaptive sharpen.
[RootSignature(RS)]
float4 ps_lsfg(VSOut i) : SV_Target {
    float2 px = float2(invW, invH);
    float3 c0 = prevTex.SampleLevel(lin, i.uv, 0).rgb;
    float3 c1 = currTex.SampleLevel(lin, i.uv, 0).rgb;

    float staticDiff = dot(abs(c1 - c0), float3(0.333, 0.333, 0.333));
    if (staticDiff < 0.01) {
        return float4(lerp(c0, c1, alpha), 1.0);
    }

    float2 bestMv = float2(0.0, 0.0);
    float bestErr = abs(luma(c0) - luma(c1));
    static const float2 taps[8] = {
        float2(-5, 0), float2(5, 0), float2(0, -5), float2(0, 5),
        float2(-3, -3), float2(3, -3), float2(-3, 3), float2(3, 3)
    };
    [unroll]
    for (int k = 0; k < 8; k++) {
        float2 mv = taps[k] * px;
        float e = abs(
            luma(prevTex.SampleLevel(lin, i.uv - mv * 0.5, 0).rgb) -
            luma(currTex.SampleLevel(lin, i.uv + mv * 0.5, 0).rgb)
        );
        if (e < bestErr) {
            bestErr = e;
            bestMv = mv;
        }
    }

    if (bestErr > 0.20) {
        return float4(lerp(c0, c1, alpha), 1.0);
    }

    float3 sPrev = prevTex.SampleLevel(lin, saturate(i.uv - bestMv * alpha), 0).rgb;
    float3 sCurr = currTex.SampleLevel(lin, saturate(i.uv + bestMv * (1.0 - alpha)), 0).rgb;
    float3 base = lerp(sPrev, sCurr, alpha);

    // Subtle adaptive sharpen to counteract bilinear interpolation softness.
    float3 nL = currTex.SampleLevel(lin, saturate(i.uv + float2(-px.x, 0.0)), 0).rgb;
    float3 nR = currTex.SampleLevel(lin, saturate(i.uv + float2( px.x, 0.0)), 0).rgb;
    float3 nU = currTex.SampleLevel(lin, saturate(i.uv + float2(0.0, -px.y)), 0).rgb;
    float3 nD = currTex.SampleLevel(lin, saturate(i.uv + float2(0.0,  px.y)), 0).rgb;
    float3 blur = (nL + nR + nU + nD) * 0.25;
    float3 sharp = saturate(base + (base - blur) * sharpness);
    return float4(sharp, 1.0);
}
"#;

pub(crate) struct AnrFg {
    mode: Mode,
    multiplier: u32,
    root: ID3D12RootSignature,
    pso: ID3D12PipelineState,
    srv_heap: ID3D12DescriptorHeap,
    rtv_heap: ID3D12DescriptorHeap,
    srv_step: u32,
    /// Ring of allocators, each with the fence value of its last submission.
    allocs: Vec<(ID3D12CommandAllocator, u64)>,
    ring: usize,
    list: ID3D12GraphicsCommandList,
    fence: ID3D12Fence,
    fence_val: u64,
    event: HANDLE,
    prev: Option<ID3D12Resource>,
    curr: Option<ID3D12Resource>,
    has_prev: bool,
    size: [u32; 2],
    format: DXGI_FORMAT,
    last_real: Option<Instant>,
    /// Which of the two SRV pairs this frame uses, and each pair's last fence value.
    parity: usize,
    srv_used: [u64; 2],
    /// Smoothed real-frame interval in seconds (0 until measured).
    ema: f32,
}

// SAFETY: D3D12 objects are free-threaded; AnrFg is owned exclusively by the presenter.
unsafe impl Send for AnrFg {}

impl Drop for AnrFg {
    fn drop(&mut self) {
        if !self.event.is_invalid() {
            // Our textures and heaps must outlive the GPU work that reads them.
            self.wait_for(self.fence_val);
            // SAFETY: event handle owned by self.
            let _ = unsafe { CloseHandle(self.event) };
        }
    }
}

impl AnrFg {
    pub(crate) fn new(
        host: &Host,
        format: DXGI_FORMAT,
        mode: Mode,
        multiplier: u32,
    ) -> windows::core::Result<Self> {
        let vs_bytes = crate::hlsl::compile_for("anr_fg_vs", HLSL_SOURCE, "vs", "vs_5_1")?;
        let ps_bytes = crate::hlsl::compile_for("anr_fg_ps", HLSL_SOURCE, mode.entry(), "ps_5_1")?;
        let device = &host.device;
        // SAFETY: compiled shader blobs stay alive through CreateRootSignature / CreateGraphicsPipelineState.
        unsafe {
            crate::pipeline::samplers::know_own(device, &vs_bytes);
            let root: ID3D12RootSignature = device.CreateRootSignature(0, &vs_bytes)?;
            let mut desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                VS: D3D12_SHADER_BYTECODE {
                    pShaderBytecode: vs_bytes.as_ptr().cast(),
                    BytecodeLength: vs_bytes.len(),
                },
                PS: D3D12_SHADER_BYTECODE {
                    pShaderBytecode: ps_bytes.as_ptr().cast(),
                    BytecodeLength: ps_bytes.len(),
                },
                SampleMask: u32::MAX,
                RasterizerState: D3D12_RASTERIZER_DESC {
                    FillMode: D3D12_FILL_MODE_SOLID,
                    CullMode: D3D12_CULL_MODE_NONE,
                    ..Default::default()
                },
                PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
                NumRenderTargets: 1,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                ..Default::default()
            };
            desc.RTVFormats[0] = format;
            desc.BlendState.RenderTarget[0].RenderTargetWriteMask =
                D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8;
            let pso: ID3D12PipelineState = device.CreateGraphicsPipelineState(&desc)?;
            let srv_heap: ID3D12DescriptorHeap =
                device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                    NumDescriptors: 4,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })?;
            let rtv_heap: ID3D12DescriptorHeap =
                device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                    NumDescriptors: 1,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_NONE,
                    NodeMask: 0,
                })?;
            let srv_step =
                device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
            // Up to 5 submissions a frame (4x): 8 keeps reuse at least a frame old.
            let allocs = (0..8)
                .map(|_| {
                    device
                        .CreateCommandAllocator::<ID3D12CommandAllocator>(
                            D3D12_COMMAND_LIST_TYPE_DIRECT,
                        )
                        .map(|a| (a, 0))
                })
                .collect::<windows::core::Result<Vec<_>>>()?;
            let list: ID3D12GraphicsCommandList =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocs[0].0, None)?;
            let _ = list.Close();
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
            let event = CreateEventW(None, false, false, None)?;
            tracing::info!(
                mode = mode.label(),
                multiplier,
                ?format,
                "native D3D12 optical-flow frame generation initialized"
            );
            Ok(Self {
                mode,
                multiplier: multiplier.clamp(2, 4),
                root,
                pso,
                srv_heap,
                rtv_heap,
                srv_step,
                allocs,
                ring: 0,
                list,
                fence,
                fence_val: 0,
                event,
                prev: None,
                curr: None,
                has_prev: false,
                size: [0, 0],
                format,
                last_real: None,
                parity: 0,
                srv_used: [0, 0],
                ema: 0.0,
            })
        }
    }

    pub(crate) fn format(&self) -> DXGI_FORMAT {
        self.format
    }

    pub(crate) fn reset_history(&mut self) {
        self.has_prev = false;
        self.last_real = None;
    }

    /// Waits until our fence reaches `val` (no-op when it already has).
    fn wait_for(&self, val: u64) {
        // SAFETY: owned fence and Win32 auto-reset event.
        unsafe {
            if self.fence.GetCompletedValue() < val
                && self.fence.SetEventOnCompletion(val, self.event).is_ok()
            {
                WaitForSingleObject(self.event, INFINITE);
            }
        }
    }

    /// Resets the list on the next ring allocator, waiting only for that
    /// allocator's last submission (no full queue drain).
    fn begin(&mut self, pso: Option<&ID3D12PipelineState>) -> bool {
        self.ring = (self.ring + 1) % self.allocs.len();
        let (alloc, used) = &self.allocs[self.ring];
        self.wait_for(*used);
        // SAFETY: the allocator's last submission has completed.
        unsafe { alloc.Reset().is_ok() && self.list.Reset(alloc, pso).is_ok() }
    }

    /// Closes and submits the list and signals our fence; no CPU wait, the
    /// queue runs our work and the following Present in order.
    fn submit(&mut self, queue: &ID3D12CommandQueue) -> bool {
        // SAFETY: list recorded since `begin`; owned fence.
        unsafe {
            let _ = self.list.Close();
            let Ok(list) = self.list.cast::<ID3D12CommandList>() else {
                return false;
            };
            queue.ExecuteCommandLists(&[Some(list)]);
            let next = self.fence_val + 1;
            if queue.Signal(&self.fence, next).is_ok() {
                self.fence_val = next;
                self.allocs[self.ring].1 = next;
            }
        }
        true
    }

    fn ensure_textures(
        &mut self,
        device: &ID3D12Device,
        width: u32,
        height: u32,
        format: DXGI_FORMAT,
    ) -> windows::core::Result<()> {
        if self.size == [width, height] && self.prev.is_some() && self.curr.is_some() {
            return Ok(());
        }
        let props = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(width),
            Height: height,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
            Flags: D3D12_RESOURCE_FLAG_NONE,
            ..Default::default()
        };
        let make = || -> windows::core::Result<ID3D12Resource> {
            let mut out: Option<ID3D12Resource> = None;
            // SAFETY: valid default heap properties and 2D texture desc.
            unsafe {
                device.CreateCommittedResource(
                    &props,
                    D3D12_HEAP_FLAG_NONE,
                    &desc,
                    D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                    None,
                    &mut out,
                )?;
            }
            out.ok_or_else(|| windows::core::Error::from_hresult(windows::core::HRESULT(-1)))
        };
        // The old textures may still be read by submitted work.
        self.wait_for(self.fence_val);
        self.prev = Some(make()?);
        self.curr = Some(make()?);
        self.size = [width, height];
        self.has_prev = false;
        Ok(())
    }

    fn write_srvs(&mut self, device: &ID3D12Device) {
        self.parity ^= 1;
        self.wait_for(self.srv_used[self.parity]);
        let (Some(prev), Some(curr)) = (&self.prev, &self.curr) else {
            return;
        };
        let srv_desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: self.format,
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_SRV {
                    MipLevels: 1,
                    ..Default::default()
                },
            },
        };
        // SAFETY: 2-descriptor shader-visible SRV heap owned by self.
        unsafe {
            let mut base = self.srv_heap.GetCPUDescriptorHandleForHeapStart();
            base.ptr += 2 * self.parity * self.srv_step as usize;
            device.CreateShaderResourceView(prev, Some(&srv_desc), base);
            let second = D3D12_CPU_DESCRIPTOR_HANDLE {
                ptr: base.ptr + self.srv_step as usize,
            };
            device.CreateShaderResourceView(curr, Some(&srv_desc), second);
        }
    }

    /// Captures the current backbuffer `back` (in `D3D12_RESOURCE_STATE_PRESENT`),
    /// emits `multiplier - 1` interpolated frames via `swap_chain.Present`, and
    /// restores the real frame onto the new current backbuffer so the caller's
    /// normal `Present()` displays the real frame.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn present_generated(
        &mut self,
        host: &Host,
        swap_chain: &IDXGISwapChain3,
        back: &ID3D12Resource,
        width: u32,
        height: u32,
        tearing: bool,
        skip_gen: bool,
    ) {
        if width < 16 || height < 16 {
            return;
        }
        if skip_gen {
            // Menus / videos: no capture, no GPU work.
            self.reset_history();
            return;
        }
        if let Err(e) = self.ensure_textures(&host.device, width, height, self.format) {
            tracing::warn!(error = %e, "anr_fg: could not allocate history textures");
            return;
        }
        let now = Instant::now();
        // Smoothed interval (after Fritchii's FrameGenPacer, GPL-3.0-or-later):
        // hitches over 100 ms are left out so one stall does not stretch the pacing.
        if let Some(dt) = self
            .last_real
            .map(|t| now.saturating_duration_since(t).as_secs_f32())
            && dt > 0.0
            && dt < 0.1
        {
            self.ema = if self.ema > 0.0 {
                self.ema + (dt - self.ema) * 0.1
            } else {
                dt
            };
        }
        self.last_real = Some(now);
        let frame_dt = Duration::from_secs_f32(if self.ema > 0.0 { self.ema } else { 0.033 });

        // 1. Snapshot real frame into `curr`.
        let Some(curr) = self.curr.clone() else {
            return;
        };
        // SAFETY: own ring allocator & list; same-queue order covers the GPU side.
        unsafe {
            if !self.begin(None) {
                return;
            }
            self.list.ResourceBarrier(&[
                transition(
                    back,
                    D3D12_RESOURCE_STATE_PRESENT,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                ),
                transition(
                    &curr,
                    D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                ),
            ]);
            self.list.CopyResource(&curr, back);
            self.list.ResourceBarrier(&[
                transition(
                    &curr,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                    D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                ),
                transition(
                    back,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                    D3D12_RESOURCE_STATE_PRESENT,
                ),
            ]);
            if !self.submit(host.queue()) {
                return;
            }
        }

        // 2. If we have a previous frame and generation is active, emit intermediate frames.
        if self.has_prev && !skip_gen && self.multiplier >= 2 {
            self.write_srvs(&host.device);
            let flags = if tearing {
                DXGI_PRESENT_ALLOW_TEARING
            } else {
                DXGI_PRESENT(0)
            };
            let pace = Duration::from_micros(
                (frame_dt.as_micros() as u64 / u64::from(self.multiplier)).clamp(1_000, 14_000),
            );
            let sharpness: f32 = match self.mode {
                Mode::Anr => 0.15,
                Mode::Lsfg => 0.25,
            };

            let mut target_back = back.clone();
            for step in 1..self.multiplier {
                let alpha = step as f32 / self.multiplier as f32;
                let constants: [u32; 4] = [
                    alpha.to_bits(),
                    (1.0_f32 / width as f32).to_bits(),
                    (1.0_f32 / height as f32).to_bits(),
                    sharpness.to_bits(),
                ];
                // SAFETY: valid D3D12 resources and owned heaps.
                unsafe {
                    let pso = self.pso.clone();
                    if !self.begin(Some(&pso)) {
                        break;
                    }
                    let rtv = self.rtv_heap.GetCPUDescriptorHandleForHeapStart();
                    host.device.CreateRenderTargetView(&target_back, None, rtv);
                    self.list.ResourceBarrier(&[transition(
                        &target_back,
                        D3D12_RESOURCE_STATE_PRESENT,
                        D3D12_RESOURCE_STATE_RENDER_TARGET,
                    )]);
                    self.list.SetGraphicsRootSignature(&self.root);
                    self.list.SetDescriptorHeaps(&[Some(self.srv_heap.clone())]);
                    self.list
                        .SetGraphicsRoot32BitConstants(0, 4, constants.as_ptr().cast(), 0);
                    self.list.SetGraphicsRootDescriptorTable(
                        1,
                        D3D12_GPU_DESCRIPTOR_HANDLE {
                            ptr: self.srv_heap.GetGPUDescriptorHandleForHeapStart().ptr
                                + 2 * self.parity as u64 * u64::from(self.srv_step),
                        },
                    );
                    self.list.RSSetViewports(&[D3D12_VIEWPORT {
                        TopLeftX: 0.0,
                        TopLeftY: 0.0,
                        Width: width as f32,
                        Height: height as f32,
                        MinDepth: 0.0,
                        MaxDepth: 1.0,
                    }]);
                    self.list
                        .RSSetScissorRects(&[windows::Win32::Foundation::RECT {
                            left: 0,
                            top: 0,
                            right: width as i32,
                            bottom: height as i32,
                        }]);
                    self.list.OMSetRenderTargets(1, Some(&rtv), false, None);
                    self.list
                        .IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
                    self.list.DrawInstanced(3, 1, 0, 0);
                    self.list.ResourceBarrier(&[transition(
                        &target_back,
                        D3D12_RESOURCE_STATE_RENDER_TARGET,
                        D3D12_RESOURCE_STATE_PRESENT,
                    )]);
                    if !self.submit(host.queue()) {
                        break;
                    }
                    let _ = swap_chain.Present(0, flags);
                }
                // Deadline from the frame's start, so submit/Present time is not added on top.
                wait_until(now + pace * step);
                // Fetch the next swap-chain backbuffer for the next generated or real frame.
                // SAFETY: valid swap chain index.
                let next_idx = unsafe { swap_chain.GetCurrentBackBufferIndex() };
                match unsafe { swap_chain.GetBuffer::<ID3D12Resource>(next_idx) } {
                    Ok(nb) => target_back = nb,
                    Err(_) => break,
                }
            }

            // Copy the real frame `curr` into the final `target_back` so host.rs's Present shows it.
            // SAFETY: valid D3D12 resources; queued before host.rs calls Present.
            unsafe {
                if self.begin(None) {
                    self.list.ResourceBarrier(&[
                        transition(
                            &curr,
                            D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                            D3D12_RESOURCE_STATE_COPY_SOURCE,
                        ),
                        transition(
                            &target_back,
                            D3D12_RESOURCE_STATE_PRESENT,
                            D3D12_RESOURCE_STATE_COPY_DEST,
                        ),
                    ]);
                    self.list.CopyResource(&target_back, &curr);
                    self.list.ResourceBarrier(&[
                        transition(
                            &target_back,
                            D3D12_RESOURCE_STATE_COPY_DEST,
                            D3D12_RESOURCE_STATE_PRESENT,
                        ),
                        transition(
                            &curr,
                            D3D12_RESOURCE_STATE_COPY_SOURCE,
                            D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                        ),
                    ]);
                    let _ = self.submit(host.queue());
                }
                self.srv_used[self.parity] = self.fence_val;
            }
        }

        // 3. Rotate history: `curr` becomes `prev` for the next real frame.
        std::mem::swap(&mut self.prev, &mut self.curr);
        self.has_prev = true;
    }
}

/// Sleeps until about 1 ms before `deadline`, then spins the rest (Windows
/// sleeps are coarse); returns at once when it has passed.
fn wait_until(deadline: Instant) {
    let left = deadline.saturating_duration_since(Instant::now());
    if left > Duration::from_millis(1) {
        std::thread::sleep(left - Duration::from_millis(1));
    }
    while Instant::now() < deadline {
        std::hint::spin_loop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_labels_and_entries_match() {
        assert_eq!(Mode::Anr.label(), "ANR-FG");
        assert_eq!(Mode::Lsfg.label(), "LSFG");
        assert_eq!(Mode::Anr.entry(), "ps_anr");
        assert_eq!(Mode::Lsfg.entry(), "ps_lsfg");
    }

    #[test]
    fn wait_until_reaches_the_deadline_and_skips_past_ones() {
        let deadline = Instant::now() + Duration::from_millis(3);
        wait_until(deadline);
        assert!(Instant::now() >= deadline);
        let t = Instant::now();
        wait_until(t.checked_sub(Duration::from_millis(5)).unwrap_or(t));
        assert!(t.elapsed() < Duration::from_millis(2));
    }
}
