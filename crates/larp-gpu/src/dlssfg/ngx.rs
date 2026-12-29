//! Direct NGX DLSS-G. Adapted from Larp More Better 0.8.1 and 0.9.0
//! (Moonshot), using our own list, two-picture cadence and fence retirement.
//! No Streamline proxy, hook or additional DLL is installed by this path.

use std::ffi::c_void;

use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R10G10B10A2_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT};

use super::{Blocked, DXGI_FORMAT, ID3D12GraphicsCommandList, ID3D12Resource, Inputs, Interface, Pictures, Refusal, View, single};
use crate::dlss::{Map, Params, succeeded};

const NGX_FEATURE_FRAME_GENERATION: i32 = 11;

pub(super) fn available() -> Result<u32, Refusal> {
    let ngx = crate::dlss::ngx().ok_or_else(|| Refusal {
        blocked: Blocked::NoUpscaler,
        why: "NGX is not ready for DLSS frame generation".into(),
    })?;
    if super::CAMERA_SOURCE.get().is_none() {
        return Err(Refusal { blocked: Blocked::GameBuild, why: super::NO_CAMERA_HOOK.into() });
    }
    ngx.check_fg_models().map_err(|why| Refusal { blocked: Blocked::NotInstalled, why })?;
    let unsupported = |why| Refusal {
        blocked: Blocked::Unsupported("Direct NGX frame generation is unavailable. See the log for details."),
        why,
    };
    let _held = crate::dlss::lock();
    let mut caps = std::ptr::null_mut();
    // SAFETY: NGX initialized the device. The parameter map only lives under the NGX lock.
    let result = unsafe { (ngx.capability)(&mut caps) };
    if !succeeded(result) || caps.is_null() {
        return Err(unsupported(format!("No NGX capabilities ({result:#x})")));
    }
    let map = Map { params: caps, layout: ngx.layout };
    let available = map.get_i32(c"FrameGeneration.Available");
    let old_driver = map.get_i32(c"FrameGeneration.NeedsUpdatedDriver");
    let init = map.get_i32(c"FrameGeneration.FeatureInitResult");
    unsafe { (ngx.destroy)(caps) };
    if old_driver.is_some_and(|v| v != 0) {
        return Err(unsupported("Direct NGX frame generation requires a newer driver".into()));
    }
    if available != Some(1) {
        return Err(unsupported(format!("NGX FrameGeneration.Available {available:?}, init result {init:?}")));
    }
    // The non-proxy presenter schedules one generated picture and one real one.
    Ok(1)
}

pub(super) struct NgxFeature {
    handle: usize,
    params: usize,
}

impl Drop for NgxFeature {
    fn drop(&mut self) {
        let Some(ngx) = crate::dlss::ngx() else { return };
        let _held = crate::dlss::lock();
        // SAFETY: the presenter retains the last Arc through completion of the list.
        unsafe {
            let result = (ngx.release)(self.handle as *mut c_void);
            if !succeeded(result) {
                tracing::warn!(result, "Direct NGX could not release frame generation");
            }
            (ngx.destroy)(self.params as *mut Params);
        }
    }
}

pub(super) fn make(
    list: &ID3D12GraphicsCommandList,
    picture: (u32, u32, i32),
    render: [u32; 2],
) -> Option<NgxFeature> {
    let ngx = crate::dlss::ngx()?;
    let _held = crate::dlss::lock();
    let mut params = std::ptr::null_mut();
    // SAFETY: the parameter map remains owned by the feature on successful creation.
    let result = unsafe { (ngx.allocate)(&mut params) };
    if !succeeded(result) || params.is_null() {
        tracing::error!(result, "No NGX parameter map for frame generation");
        return None;
    }
    let map = Map { params, layout: ngx.layout };
    map.set_u32(c"CreationNodeMask", 1);
    map.set_u32(c"VisibilityNodeMask", 1);
    map.set_i32(c"FreeMemOnReleaseFeature", 1);
    map.set_u32(c"Width", picture.0);
    map.set_u32(c"Height", picture.1);
    map.set_u32(c"DLSSG.BackbufferFormat", picture.2 as u32);
    map.set_u32(c"DLSSG.InternalWidth", render[0]);
    map.set_u32(c"DLSSG.InternalHeight", render[1]);
    map.set_u32(c"DLSSG.DynamicResolution", 1);

    let mut handle = std::ptr::null_mut();
    let result = unsafe { (ngx.create)(list.as_raw(), NGX_FEATURE_FRAME_GENERATION, params, &mut handle) };
    if !succeeded(result) || handle.is_null() {
        unsafe { (ngx.destroy)(params) };
        tracing::error!(result, ?picture, ?render, "Direct NGX could not create frame generation");
        return None;
    }
    Some(NgxFeature { handle: handle as usize, params: params as usize })
}

pub(super) struct Frame<'a> {
    pub pictures: &'a Pictures,
    pub inputs: &'a Inputs,
    pub view: &'a View,
    pub earlier: Option<&'a View>,
    pub reset: bool,
    pub hudless: Option<&'a ID3D12Resource>,
}

impl NgxFeature {
    pub(super) fn generate(
        &self,
        list: &ID3D12GraphicsCommandList,
        frame: Frame<'_>,
        anchor: &mut Option<[f64; 3]>,
    ) -> Result<(), String> {
        let Frame { pictures, inputs, view, earlier, reset, hudless } = frame;
        let [clip_to_earlier, earlier_to_clip] = fg_reprojection(view, earlier, reset);
        let eye = [0, 1, 2].map(|i| view.to_world[3][i]);
        let origin = anchor.filter(|_| !reset).unwrap_or(eye);
        let evaluation = Evaluation {
            feature: self,
            pictures,
            inputs,
            view,
            camera_pos: [0, 1, 2].map(|i| (eye[i] - origin[i]) as f32),
            clip_to_earlier,
            earlier_to_clip,
            reset,
            hudless,
        };
        let result = evaluate(list, &evaluation);
        if !succeeded(result) {
            return Err(format!("Direct NGX generation failed ({result:#x})"));
        }
        *anchor = Some(origin);
        Ok(())
    }
}

pub(super) fn backing_extent(inputs: &Inputs) -> [u32; 2] {
    let depth = inputs.copies.made_for[0];
    backing_render_extent(inputs.render, (depth.Width, depth.Height, depth.Format.0))
}

const fn backing_render_extent(render: [u32; 2], depth_made_for: (u64, u32, i32)) -> [u32; 2] {
    let bw = if depth_made_for.0 > u32::MAX as u64 {
        u32::MAX
    } else {
        depth_made_for.0 as u32
    };
    let w = if bw > render[0] { bw } else { render[0] };
    let h = if depth_made_for.1 > render[1] { depth_made_for.1 } else { render[1] };
    [w, h]
}


pub(crate) const FG_IDENTITY: [[f32; 4]; 4] = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

fn fg_reprojection(view: &View, earlier: Option<&View>, reset: bool) -> [[[f32; 4]; 4]; 2] {
    match earlier.filter(|_| !reset) {
        Some(earlier) => [single(&view.clip_to_clip_of(earlier)), single(&earlier.clip_to_clip_of(view))],
        None => [FG_IDENTITY; 2],
    }
}

struct Evaluation<'a> {
    feature: &'a NgxFeature,
    pictures: &'a Pictures,
    inputs: &'a Inputs,
    view: &'a View,
    camera_pos: [f32; 3],
    clip_to_earlier: [[f32; 4]; 4],
    earlier_to_clip: [[f32; 4]; 4],
    reset: bool,
    /// Optional separate HUD-less tag for NGX's own recomposition.
    hudless: Option<&'a ID3D12Resource>,
}

/// Direct NGX uses signed pixel scales. Streamline normalizes separately.
fn ngx_motion_params(
    vectors_scale: [f32; 2],
    vectors_size: [u32; 2],
    jitter: [f32; 2],
) -> [(&'static std::ffi::CStr, f32); 4] {
    let [mvec_x, mvec_y] = [0, 1].map(|i| {
        if vectors_scale[i] == 0.0 { vectors_size[i] as f32 } else { vectors_scale[i] }
    });
    [
        (c"DLSSG.JitterOffsetX", jitter[0]),
        (c"DLSSG.JitterOffsetY", jitter[1]),
        (c"DLSSG.MvecScaleX", mvec_x),
        (c"DLSSG.MvecScaleY", mvec_y),
    ]
}

/// RGB10 carries PQ only when the swap chain is presenting HDR10.
fn ngx_color_buffers_hdr(format: DXGI_FORMAT, hdr_active: bool) -> bool {
    format == DXGI_FORMAT_R16G16B16A16_FLOAT || (format == DXGI_FORMAT_R10G10B10A2_UNORM && hdr_active)
}

#[cfg(test)]
#[test]
fn ngx_color_buffers_hdr_distinguishes_hdr10_from_sdr_rgb10() {
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;

    assert!(ngx_color_buffers_hdr(DXGI_FORMAT_R10G10B10A2_UNORM, true));
    assert!(!ngx_color_buffers_hdr(DXGI_FORMAT_R10G10B10A2_UNORM, false));
    assert!(ngx_color_buffers_hdr(DXGI_FORMAT_R16G16B16A16_FLOAT, false));
    assert!(ngx_color_buffers_hdr(DXGI_FORMAT_R16G16B16A16_FLOAT, true));
    assert!(!ngx_color_buffers_hdr(DXGI_FORMAT_R8G8B8A8_UNORM, true));
    assert!(!ngx_color_buffers_hdr(DXGI_FORMAT_R8G8B8A8_UNORM, false));
}

/// Record a single interpolated picture. Matrix pointers stay live through the call.
fn evaluate(list: &ID3D12GraphicsCommandList, e: &Evaluation) -> u32 {
    let Some(ngx) = crate::dlss::ngx() else { return 0xBAD0_0000 };
    let map = Map { params: e.feature.params as *mut Params, layout: ngx.layout };
    let (inputs, view) = (e.inputs, e.view);
    let to_clip = single(&view.to_clip);
    let from_clip = single(&view.from_clip);
    let identity = single(&[[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]]);
    let [right, up, forward, _] = view.axes();
    let at = e.camera_pos;
    let _held = crate::dlss::lock();
    map.set_resource(c"DLSSG.Backbuffer", e.pictures.kept.as_raw());
    map.set_resource(c"DLSSG.MVecs", inputs.copies.vectors.as_raw());
    map.set_resource(c"DLSSG.Depth", inputs.copies.depth.as_raw());
    map.set_resource(
        c"DLSSG.HUDLess",
        e.hudless.map_or(std::ptr::null_mut(), |t| t.as_raw()),
    );
    map.set_resource(c"DLSSG.UI", std::ptr::null_mut());
    map.set_resource(c"DLSSG.UIAlpha", std::ptr::null_mut());
    map.set_resource(c"DLSSG.BidirectionalDistortionField", std::ptr::null_mut());
    map.set_resource(c"DLSSG.OutputInterpolated", e.pictures.generated[0].as_raw());
    map.set_resource(c"DLSSG.OutputReal", std::ptr::null_mut());
    map.set_resource(c"DLSSG.OutputDisableInterpolation", std::ptr::null_mut());
    map.set_u32(c"DLSSG.MultiFrameCount", 1);
    map.set_u32(c"DLSSG.MultiFrameIndex", 1);
    map.set_pointer(c"DLSSG.CameraViewToClip", to_clip.as_ptr().cast());
    map.set_pointer(c"DLSSG.ClipToCameraView", from_clip.as_ptr().cast());
    map.set_pointer(c"DLSSG.ClipToLensClip", identity.as_ptr().cast());
    map.set_pointer(c"DLSSG.ClipToPrevClip", e.clip_to_earlier.as_ptr().cast());
    map.set_pointer(c"DLSSG.PrevClipToClip", e.earlier_to_clip.as_ptr().cast());
    for (name, value) in ngx_motion_params(inputs.vectors_scale, inputs.vectors_size, inputs.jitter) {
        map.set_f32(name, value);
    }
    map.set_f32(c"DLSSG.CameraPinholeOffsetX", 0.0);
    map.set_f32(c"DLSSG.CameraPinholeOffsetY", 0.0);
    for (names, v) in [
        ([c"DLSSG.CameraPosX", c"DLSSG.CameraPosY", c"DLSSG.CameraPosZ"], at),
        ([c"DLSSG.CameraUpX", c"DLSSG.CameraUpY", c"DLSSG.CameraUpZ"], up),
        ([c"DLSSG.CameraRightX", c"DLSSG.CameraRightY", c"DLSSG.CameraRightZ"], right),
        ([c"DLSSG.CameraFwdX", c"DLSSG.CameraFwdY", c"DLSSG.CameraFwdZ"], forward),
    ] {
        for (name, value) in names.into_iter().zip(v) {
            map.set_f32(name, value);
        }
    }
    map.set_f32(c"DLSSG.CameraNear", view.near);
    map.set_f32(c"DLSSG.CameraFar", view.far);
    map.set_f32(c"DLSSG.CameraFOV", view.fov);
    map.set_f32(c"DLSSG.CameraAspectRatio", view.aspect);
    map.set_u32(
        c"DLSSG.ColorBuffersHDR",
        u32::from(ngx_color_buffers_hdr(DXGI_FORMAT(e.pictures.made_for.2), crate::hdr::hdr_active())),
    );
    map.set_u32(c"DLSSG.DepthInverted", u32::from(inputs.depth_inverted));
    map.set_u32(c"DLSSG.CameraMotionIncluded", 1);
    map.set_u32(c"DLSSG.Reset", u32::from(e.reset));
    map.set_u32(c"DLSSG.NotRenderingGameFrames", 0);
    map.set_u32(c"DLSSG.OrthoProjection", 0);
    map.set_u32(c"DLSSG.MvecDilated", 0);
    map.set_u32(c"DLSSG.MvecJittered", u32::from(inputs.vectors_jittered));
    map.set_u32(c"DLSSG.MenuDetectionEnabled", 0);
    // The title's textures may be larger than the part a frame uses.
    for (base, size, used) in [
        ([c"DLSSG.MVecsSubrectBaseX", c"DLSSG.MVecsSubrectBaseY"], [c"DLSSG.MVecsSubrectWidth", c"DLSSG.MVecsSubrectHeight"], inputs.vectors_size),
        ([c"DLSSG.DepthSubrectBaseX", c"DLSSG.DepthSubrectBaseY"], [c"DLSSG.DepthSubrectWidth", c"DLSSG.DepthSubrectHeight"], inputs.render),
    ] {
        map.set_u32(base[0], 0);
        map.set_u32(base[1], 0);
        map.set_u32(size[0], used[0]);
        map.set_u32(size[1], used[1]);
    }
    // SAFETY: an open list of ours, a live feature and its map; the
    // matrices the map points to live until the call returns.
    unsafe { (ngx.evaluate)(list.as_raw(), e.feature.handle as *const c_void, map.params, std::ptr::null()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_ngx_motion_vectors_scale_to_signed_pixels() {
        let size = [2560, 1440];
        let jitter = [0.25, -0.375];
        for grid in [size, [3840, 2160]] {
            let [_, _, x, y] = ngx_motion_params([0.0, 0.0], grid, jitter).map(|(_, v)| v);
            assert_eq!([x, y], grid.map(|v| v as f32));
        }
        assert_eq!(ngx_motion_params([2560.0, 1440.0], size, jitter), [
            (c"DLSSG.JitterOffsetX", 0.25),
            (c"DLSSG.JitterOffsetY", -0.375),
            (c"DLSSG.MvecScaleX", 2560.0),
            (c"DLSSG.MvecScaleY", 1440.0),
        ]);
        assert_eq!(ngx_motion_params([-1280.0, 720.0], size, jitter).map(|(_, value)| value), [
            0.25, -0.375, -1280.0, 720.0,
        ]);
    }

    #[test]
    fn backing_render_extent_stabilizes_ngx_feature_key_across_drs_subrects() {
        let backing_1440p = (2560u64, 1440u32, 41i32);
        assert_eq!(super::backing_render_extent([2560, 1440], backing_1440p), [2560, 1440]);
        assert_eq!(super::backing_render_extent([2176, 1224], backing_1440p), [2560, 1440]);
        assert_eq!(super::backing_render_extent([1707, 960], backing_1440p), [2560, 1440]);
    }
}
