//! Experimental minimap placement and scale, applied before HUD composition.
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

// The stock 4K interface is drawn separately and stretched over the output.
// The dedicated ultrawide UI plane already has its own projection.
static OUTPUT: std::sync::OnceLock<(u32, u32)> = std::sync::OnceLock::new();

pub fn set_canvas(output: (u32, u32), plane: Option<(u32, u32)>) {
    if plane == Some((3840, 2160)) && output.0 > 0 && output.1 > 0 {
        let _ = OUTPUT.set(output);
    }
}

// The title's stock interface has a fixed 16:9 stage. Do not write new
// dimensions into the pause-map stubs or resize a live title allocation.
static STOCK: std::sync::OnceLock<(u32, u32)> = std::sync::OnceLock::new();
static PROJECTED: AtomicBool = AtomicBool::new(false);

pub fn allow_stock_projection(output: (u32, u32)) {
    let _ = STOCK.set(output);
}

fn centered_share((w, h): (u32, u32)) -> [f32; 2] {
    let ratio = (h as f32 * 16.0) / (w as f32 * 9.0);
    [ratio.min(1.0), ratio.recip().min(1.0)]
}

pub(crate) fn stock_projection(size: [u32; 2], mut planes: impl Iterator<Item = (u32, u32)>) {
    let output = (size[0], size[1]);
    let centered = STOCK.get() == Some(&output)
        && OUTPUT.get() == Some(&output)
        && active_virtual_size().is_none()
        && !active()
        && planes.any(|plane| plane == (3840, 2160));
    PROJECTED.store(centered, Ordering::Release);
}

pub(crate) fn projecting() -> bool {
    PROJECTED.load(Ordering::Acquire)
}

pub(crate) fn project_interface(
    mut viewport: windows::Win32::Graphics::Direct3D12::D3D12_VIEWPORT,
    plane: (u64, u32),
) -> windows::Win32::Graphics::Direct3D12::D3D12_VIEWPORT {
    if plane == (3840, 2160) && PROJECTED.load(Ordering::Acquire)
        && let Some(&output) = STOCK.get()
    {
        let [x, y] = centered_share(output);
        viewport.TopLeftX += viewport.Width * (1.0 - x) * 0.5;
        viewport.TopLeftY += viewport.Height * (1.0 - y) * 0.5;
        viewport.Width *= x;
        viewport.Height *= y;
    }
    viewport
}

fn unproject([x, y]: [f32; 2], [sx, sy]: [f32; 2]) -> Option<[f32; 2]> {
    let p = [(x - 0.5) / sx + 0.5, (y - 0.5) / sy + 0.5];
    p.iter().all(|v| (0.0..=1.0).contains(v)).then_some(p)
}

// Map rays stay relative to the scene. Only menu widgets use the UI stage.
pub fn menu_point(point: [f32; 2]) -> Option<[f32; 2]> {
    if PROJECTED.load(Ordering::Acquire) {
        return unproject(point, centered_share(*STOCK.get()?));
    }
    Some(point)
}

static EDGES: AtomicBool = AtomicBool::new(false);
static SCALE: AtomicU32 = AtomicU32::new(1.0f32.to_bits());
static ACTIVE_STAGE: AtomicU64 = AtomicU64::new(0);

pub fn set_active_virtual_size(stage: (u32, u32)) {
    ACTIVE_STAGE.store(
        u64::from(stage.0) | u64::from(stage.1) << 32,
        Ordering::Release,
    );
}

pub fn active_virtual_size() -> Option<(u32, u32)> {
    let value = ACTIVE_STAGE.load(Ordering::Acquire);
    (value != 0).then_some((value as u32, (value >> 32) as u32))
}

pub fn ask_placement(value: f64) {
    EDGES.store(value == 1.0, Ordering::Relaxed);
}

pub fn ask_scale(value: f64) {
    let value = if value.is_finite() {
        value.clamp(0.5, 1.5) as f32
    } else {
        1.0
    };
    SCALE.store(value.to_bits(), Ordering::Relaxed);
}

/// `LARP_EXPERIMENTAL_VIRTUAL_HUD=1`: the experimental virtual HUD, read
/// once for the run. Every reader of the switch asks here, so all agree.
pub fn virtual_hud() -> bool {
    static VIRTUAL: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *VIRTUAL.get_or_init(|| {
        let value = crate::startup::var("LARP_EXPERIMENTAL_VIRTUAL_HUD").ok();
        virtual_hud_said(value.as_deref())
    })
}

fn virtual_hud_said(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

pub(crate) fn active() -> bool {
    (EDGES.load(Ordering::Relaxed) || f32::from_bits(SCALE.load(Ordering::Relaxed)) != 1.0)
        && OUTPUT.get().is_some()
        && active_virtual_size().is_none()
}

/// Virtual dimensions used for layout. A larger virtual surface makes the
/// authored UI proportionally smaller when the title maps it to the output.
/// The centered mode uses the 16:9 authored stage, while the edge mode
/// spans the actual output aspect ratio.
pub(crate) fn virtual_size(output: (u32, u32), edges: bool, scale: f32) -> Option<(u32, u32)> {
    let (width, height) = output;
    if width == 0 || height == 0 || !scale.is_finite() || !(0.5..=1.5).contains(&scale) {
        return None;
    }
    let base_height = 2160.0_f64 / f64::from(scale);
    let base_width = if edges {
        base_height * f64::from(width) / f64::from(height)
    } else {
        base_height * 16.0 / 9.0
    };
    if base_width > 16384.0 || base_height > 16384.0 {
        return None;
    }
    Some((base_width.round() as u32, base_height.round() as u32))
}

/// Whether the screen-edge layout was selected for this run.
pub fn selected_edges() -> bool {
    EDGES.load(Ordering::Relaxed)
}

/// Read the choices fixed for this run before title initialization.
pub fn selected_virtual_size(output: (u32, u32)) -> Option<(u32, u32)> {
    virtual_size(
        output,
        EDGES.load(Ordering::Relaxed),
        f32::from_bits(SCALE.load(Ordering::Relaxed)),
    )
}

pub(crate) fn viewport(
    original: windows::Win32::Graphics::Direct3D12::D3D12_VIEWPORT,
    minimap: bool,
) -> Option<windows::Win32::Graphics::Direct3D12::D3D12_VIEWPORT> {
    if !minimap || !active() {
        return None;
    }
    radar_rect(
        original,
        *OUTPUT.get()?,
        EDGES.load(Ordering::Relaxed),
        f32::from_bits(SCALE.load(Ordering::Relaxed)),
    )
}

fn radar_rect(
    original: windows::Win32::Graphics::Direct3D12::D3D12_VIEWPORT,
    (width, height): (u32, u32),
    edges: bool,
    scale: f32,
) -> Option<windows::Win32::Graphics::Direct3D12::D3D12_VIEWPORT> {
    let (stage_width, stage_height) = virtual_size((width, height), false, 1.0)?;
    // Never start off the left edge on a narrower-than-16:9 display.
    let ratio = ((height as f32 * stage_width as f32) / (width as f32 * stage_height as f32)).min(1.0);
    virtual_size((width, height), edges, scale)?;
    let left = if edges { 0.0 } else { 1920.0 * (1.0 - ratio) };
    Some(windows::Win32::Graphics::Direct3D12::D3D12_VIEWPORT {
        TopLeftX: left,
        TopLeftY: 2160.0 * (1.0 - scale),
        Width: 3840.0 * ratio * scale,
        Height: 2160.0 * scale,
        ..original
    })
}

#[cfg(test)]
mod tests {
    use super::{virtual_hud_said, virtual_size};

    #[test]
    fn centered_interface_preserves_the_middle_and_rejects_outside_clicks() {
        let wide = super::centered_share((5120, 1440));
        assert_eq!(wide, [0.5, 1.0]);
        assert_eq!(super::unproject([0.25, 0.5], wide), Some([0.0, 0.5]));
        assert_eq!(super::unproject([0.1, 0.5], wide), None);
        let tall = super::centered_share((1440, 1080));
        assert_eq!(tall, [1.0, 0.75]);
        assert_eq!(super::unproject([0.5, 0.5], tall), Some([0.5, 0.5]));
        assert_eq!(super::unproject([0.5, 0.95], tall), None);
    }

    #[test]
    fn radar_scale_holds_the_lower_left_anchor_and_preserves_depth() {
        use windows::Win32::Graphics::Direct3D12::D3D12_VIEWPORT;
        let old = D3D12_VIEWPORT { MinDepth: 0.1, MaxDepth: 0.9, ..Default::default() };
        for scale in [0.5, 0.75, 1.0, 1.25, 1.5] {
            let centered = super::radar_rect(old, (5120, 1440), false, scale).unwrap();
            assert_eq!(centered.TopLeftX, 960.0);
            assert_eq!(centered.Width, 1920.0 * scale);
            assert_eq!(centered.TopLeftY + centered.Height, 2160.0);
            assert_eq!((centered.MinDepth, centered.MaxDepth), (old.MinDepth, old.MaxDepth));
            let edge = super::radar_rect(old, (5120, 1440), true, scale).unwrap();
            assert_eq!(edge.TopLeftX, 0.0);
            assert_eq!(edge.Width, centered.Width);
        }
        assert_eq!(super::radar_rect(old, (1440, 1080), false, 1.0).unwrap().TopLeftX, 0.0);
        assert!(super::radar_rect(old, (0, 0), false, 1.0).is_none());
    }

    /// cmd keeps the space in `set LARP_EXPERIMENTAL_VIRTUAL_HUD=1 && larp ...`.
    #[test]
    fn the_virtual_hud_switch_ignores_surrounding_whitespace() {
        for on in ["1", "1 ", " 1", "1\r\n"] {
            assert!(virtual_hud_said(Some(on)), "{on:?} turns it on");
        }
        for off in ["0", "", " ", "10", "on"] {
            assert!(!virtual_hud_said(Some(off)), "{off:?} leaves it off");
        }
        assert!(!virtual_hud_said(None));
    }

    #[test]
    fn virtual_dimensions_preserve_layout_across_aspects_and_scales() {
        assert_eq!(virtual_size((3440, 1440), false, 1.0), Some((3840, 2160)));
        assert_eq!(virtual_size((3440, 1440), true, 1.0), Some((5160, 2160)));
        assert_eq!(virtual_size((3440, 1440), true, 0.75), Some((6880, 2880)));
        assert_eq!(virtual_size((5120, 1440), true, 1.0), Some((7680, 2160)));
        assert_eq!(virtual_size((2560, 1440), true, 1.0), Some((3840, 2160)));
        assert_eq!(virtual_size((0, 1440), true, 1.0), None);
        assert_eq!(virtual_size((3440, 1440), true, f32::NAN), None);
        assert_eq!(virtual_size((16384, 360), true, 0.5), None);
    }
}
