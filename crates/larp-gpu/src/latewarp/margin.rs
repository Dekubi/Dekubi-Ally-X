//! A mirrored border round the picture and depth Frame Warp turns, cut off again after it: the
//! warp then finds texture past the edge, where it would repeat a single line of pixels. It
//! cannot show what the camera did not see.
//!
//! After tomk134/vodka-fw patch `1d559c9a` (GPL-3.0-or-later, co-authored by Claude Fable 5.2)
//! via VODKA 0.7.5 (skuza-oss).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::READ_REST;
use crate::host::transition;
use crate::mvfg::{make_resource, read_format, texture_desc};

const SOURCE: &str = include_str!("margin.hlsl");
const VIEWS: u32 = 4;
/// Descriptor tables, used in turn: many more than lists of ours are ever in flight.
const TABLES: u32 = 64;
const WRITE: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;

/// Sizes of one padded warp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Layout {
    pub(super) size: [u32; 2],
    pub(super) pad: u32,
    depth: [u32; 2],
    depth_pad: [u32; 2],
}

impl Layout {
    /// `size`: the picture; `depth`: the part of the depth used. `None` where the border does
    /// not fit.
    pub(super) fn new(size: [u32; 2], depth: [u32; 2], pad: u32) -> Option<Self> {
        let limit = D3D12_REQ_TEXTURE2D_U_OR_V_DIMENSION;
        let mut depth_pad = [0; 2];
        for i in 0..2 {
            if pad == 0 || size[i] < pad || size[i] > limit - 2 * pad || depth[i] == 0 {
                return None;
            }
            // Each axis on its own, to the nearest depth texel.
            let n = (pad * depth[i] + size[i] / 2) / size[i];
            if n == 0 || n > depth[i] || depth[i] + 2 * n > limit {
                return None;
            }
            depth_pad[i] = n;
        }
        Some(Self { size, pad, depth, depth_pad })
    }

    pub(super) fn wide(&self) -> [u32; 2] {
        self.size.map(|n| n + 2 * self.pad)
    }

    pub(super) fn wide_depth(&self) -> [u32; 2] {
        [0, 1].map(|i| self.depth[i] + 2 * self.depth_pad[i])
    }

    /// The projection (row vectors) of the wider picture: its x and y shrink to the middle.
    pub(super) fn widen(&self, mut to_clip: [[f32; 4]; 4]) -> [[f32; 4]; 4] {
        for i in 0..2 {
            let scale = self.size[i] as f32 / self.wide()[i] as f32;
            for row in &mut to_clip {
                row[i] *= scale;
            }
        }
        to_clip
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
        .get_or_init(|| Shared::new(device).map_err(|e| format!("its shader ({e})")))
        .as_ref()
        .map_err(Clone::clone)
}

impl Shared {
    fn new(device: &ID3D12Device) -> windows::core::Result<Self> {
        let range = |kind, at| D3D12_DESCRIPTOR_RANGE {
            RangeType: kind,
            NumDescriptors: 2,
            OffsetInDescriptorsFromTableStart: at,
            ..Default::default()
        };
        let ranges = [
            range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 0),
            range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, 2),
        ];
        let root = crate::host::root_signature_from_params(
            device,
            &[
                crate::host::root_param_constants(0, 8),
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
            ],
        )?;
        let code = crate::host::compile(
            SOURCE,
            windows::core::s!("main"),
            windows::core::s!("cs_5_1"),
        )?;
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        // SAFETY: the description borrows the root signature and the code for the call.
        unsafe {
            let pso = device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE {
                    pShaderBytecode: code.as_ptr().cast(),
                    BytecodeLength: code.len(),
                },
                ..Default::default()
            })?;
            let views: ID3D12DescriptorHeap =
                device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: kind,
                    NumDescriptors: TABLES * VIEWS,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })?;
            Ok(Self {
                cpu: views.GetCPUDescriptorHandleForHeapStart().ptr,
                gpu: views.GetGPUDescriptorHandleForHeapStart().ptr,
                step: device.GetDescriptorHandleIncrementSize(kind),
                next: AtomicU32::new(0),
                root,
                pso,
                views,
            })
        }
    }
}

/// The wide textures of one size: picture and depth rest in [`READ_REST`], the warp's output in
/// `COPY_SOURCE`.
#[derive(Clone)]
pub(super) struct Targets {
    /// The picture's size, format and border, and the depth texture's whole size.
    key: ([u32; 2], DXGI_FORMAT, u32, [u32; 2]),
    pub(super) color: ID3D12Resource,
    pub(super) depth: ID3D12Resource,
    pub(super) out: ID3D12Resource,
}

impl Targets {
    /// `held`, if it is of this size, else new ones. The depth is made for the whole of the
    /// title's texture, so a render size that changes from frame to frame makes nothing new.
    pub(super) fn of(
        held: Option<&Targets>,
        layout: &Layout,
        format: DXGI_FORMAT,
        depth: &ID3D12Resource,
    ) -> Result<Targets, String> {
        if !matches!(
            format,
            DXGI_FORMAT_R8G8B8A8_UNORM
                | DXGI_FORMAT_B8G8R8A8_UNORM
                | DXGI_FORMAT_R10G10B10A2_UNORM
                | DXGI_FORMAT_R16G16B16A16_FLOAT
        ) {
            return Err(format!("a picture of format {}", format.0));
        }
        // SAFETY: a plain read of the description.
        let desc = unsafe { depth.GetDesc() };
        let whole = [desc.Width as u32, desc.Height];
        if layout.depth[0] > whole[0] || layout.depth[1] > whole[1] {
            return Err("a depth smaller than the frame says".to_owned());
        }
        let key = (layout.size, format, layout.pad, whole);
        if let Some(t) = held.filter(|t| t.key == key) {
            return Ok(t.clone());
        }
        let deepest = Layout::new(layout.size, whole, layout.pad)
            .ok_or("no room for its border")?
            .wide_depth();
        let uav = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
        let wide = texture_desc(layout.wide(), format, uav);
        // Another upscaler quality changes only the depth.
        let same = held.filter(|t| (t.key.0, t.key.1, t.key.2) == (key.0, key.1, key.2));
        let (color, out) = match same {
            Some(t) => (t.color.clone(), t.out.clone()),
            None => (
                make_resource(&wide, READ_REST, "frame warp's wide picture")?,
                make_resource(&wide, super::WRITE_REST, "frame warp's wide output")?,
            ),
        };
        Ok(Targets {
            key,
            color,
            depth: make_resource(
                &texture_desc(deepest, DXGI_FORMAT_R32_FLOAT, uav),
                READ_REST,
                "frame warp's wide depth",
            )?,
            out,
        })
    }

    pub(super) fn same_as(&self, other: &Targets) -> bool {
        self.key == other.key
    }
}

/// Fills the wide picture and depth. `color` and `depth` are in [`READ_REST`]. Nothing is
/// recorded on an error.
pub(super) fn fill(
    list: &ID3D12GraphicsCommandList,
    layout: &Layout,
    color: &ID3D12Resource,
    depth: &ID3D12Resource,
    targets: &Targets,
) -> Result<(), String> {
    let device = &crate::host::host().ok_or("no host device")?.device;
    let shared = shared(device)?;
    let at = shared.next.fetch_add(1, Relaxed) % TABLES * VIEWS * shared.step;
    let cpu = |i: u32| D3D12_CPU_DESCRIPTOR_HANDLE {
        ptr: shared.cpu + (at + i * shared.step) as usize,
    };
    // SAFETY: descriptors of our own heap; an open list; the inputs are in a shader's read
    // state and only our own two textures change theirs.
    unsafe {
        let depth_format = read_format(depth.GetDesc().Format);
        for (i, source, target, format) in [
            (0, color, &targets.color, targets.key.1),
            (1, depth, &targets.depth, depth_format),
        ] {
            let view = D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: format,
                ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                    Texture2D: D3D12_TEX2D_SRV {
                        MipLevels: 1,
                        ..Default::default()
                    },
                },
            };
            device.CreateShaderResourceView(source, Some(&view), cpu(i));
            device.CreateUnorderedAccessView(target, None, None, cpu(i + 2));
        }
        let both = |from, to| {
            [
                transition(&targets.color, from, to),
                transition(&targets.depth, from, to),
            ]
        };
        let [w, h] = layout.size;
        let [dw, dh] = layout.depth;
        let [dx, dy] = layout.depth_pad;
        let bounds = [w, h, dw, dh, layout.pad, layout.pad, dx, dy];
        let [x, y] = [0, 1].map(|i| layout.wide()[i].max(layout.wide_depth()[i]).div_ceil(8));
        list.SetDescriptorHeaps(&[Some(shared.views.clone())]);
        list.SetComputeRootSignature(&shared.root);
        list.SetPipelineState(&shared.pso);
        list.SetComputeRoot32BitConstants(0, 8, bounds.as_ptr().cast(), 0);
        list.SetComputeRootDescriptorTable(
            1,
            D3D12_GPU_DESCRIPTOR_HANDLE {
                ptr: shared.gpu + u64::from(at),
            },
        );
        list.ResourceBarrier(&both(READ_REST, WRITE));
        list.Dispatch(x, y, 1);
        list.ResourceBarrier(&both(WRITE, READ_REST));
    }
    Ok(())
}

/// Copies the middle of the wide output (in `COPY_SOURCE`) to `back` (in `COPY_DEST`).
pub(super) fn cut(
    list: &ID3D12GraphicsCommandList,
    layout: &Layout,
    targets: &Targets,
    back: &ID3D12Resource,
) {
    let place = |r: &ID3D12Resource| D3D12_TEXTURE_COPY_LOCATION {
        // SAFETY: borrowed for the call below.
        pResource: unsafe { std::mem::transmute_copy(r) },
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
            SubresourceIndex: 0,
        },
    };
    let middle = D3D12_BOX {
        left: layout.pad,
        top: layout.pad,
        front: 0,
        right: layout.pad + layout.size[0],
        bottom: layout.pad + layout.size[1],
        back: 1,
    };
    // SAFETY: formats of one family, a box inside the output as big as `back`.
    unsafe { list.CopyTextureRegion(&place(back), 0, 0, 0, &place(&targets.out), Some(&middle)) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn depth_border_follows_the_pictures() {
        let l = Layout::new([2560, 1440], [1280, 720], 96).unwrap();
        assert_eq!((l.wide(), l.wide_depth()), ([2752, 1632], [1376, 816]));
        assert!(Layout::new([2560, 1440], [1280, 720], 0).is_none());
        assert!(Layout::new([64, 64], [64, 64], 96).is_none());
        assert!(Layout::new([16384, 1440], [1280, 720], 96).is_none());
    }

    #[test]
    fn a_point_keeps_its_pixel_in_the_wider_picture() {
        let l = Layout::new([2560, 1440], [1280, 720], 96).unwrap();
        let clip = [
            [1.2, 0.0, 0.0, 0.0],
            [0.0, 2.1, 0.0, 0.0],
            [0.0, 0.0, 0.0, -1.0],
            [0.0, 0.0, 0.1, 0.0],
        ];
        let p = [0.3f32, -0.2, -2.0, 1.0];
        let pixel = |m: [[f32; 4]; 4], size: [u32; 2]| {
            let c = [0, 1, 3].map(|j| (0..4).map(|i| p[i] * m[i][j]).sum::<f32>());
            [
                (c[0] / c[2] * 0.5 + 0.5) * size[0] as f32,
                (0.5 - c[1] / c[2] * 0.5) * size[1] as f32,
            ]
        };
        let (a, b) = (pixel(clip, l.size), pixel(l.widen(clip), l.wide()));
        assert!((b[0] - a[0] - 96.0).abs() < 0.01 && (b[1] - a[1] - 96.0).abs() < 0.01);
    }

    #[test]
    fn the_shader_compiles() {
        crate::host::compile(SOURCE, windows::core::s!("main"), windows::core::s!("cs_5_1"))
            .unwrap();
    }
}
