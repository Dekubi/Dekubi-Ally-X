//! Opt-in projection and resolve camera paths adapted from Larp More Better (Moonshot).
//! The GPU constant buffer is right-handed here, as are the local FG matrices.
//! Never substitute one source for another in the middle of a history.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use super::{Camera, HostList, Inputs, View};
use crate::descriptor::View as Descriptor;
use crate::resource::HostTexture;
use crate::rrraw::hit::{Camera as Pose, jitter_matches};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Real,
    Projection,
    Synced,
}

fn parse(text: &str) -> Mode {
    match text.trim().to_ascii_lowercase().as_str() {
        "projection" | "static" | "identity" | "0" | "off" | "false" => Mode::Projection,
        "synced" | "gpu" => Mode::Synced,
        _ => Mode::Real,
    }
}

pub(super) fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| parse(&crate::startup::var("LARP_FG_CAMERA").unwrap_or_default()))
}

#[inline]
pub(crate) fn syncing() -> bool {
    mode() == Mode::Synced && (super::generated_each() != 0 || crate::xefg::presents())
}

pub(crate) fn bindings(hash: &str) -> Option<(u64, u64)> {
    match hash {
        "71883e40620a567a" => Some((152, 752)),
        "4031c6c05fa7ec48" => Some((144, 448)),
        _ => None,
    }
}

pub(crate) fn handle(base: u64, offset: u64, start: u64, end: u64) -> Option<u64> {
    const STRIDE: u64 = 32;
    let bytes = offset.checked_mul(4)?;
    if start == 0 || !base.checked_sub(start)?.is_multiple_of(STRIDE) || !bytes.is_multiple_of(STRIDE) {
        return None;
    }
    let at = base.checked_add(bytes)?;
    (at.checked_add(STRIDE)? <= end).then_some(at)
}

fn pose(view: Descriptor, list: &HostList) -> Option<Pose> {
    let (addr, len) = match view {
        Descriptor::Constant(addr, len) => (addr, u64::from(len)),
        Descriptor::Placed(_, resource, desc) if resource[0] == 1 => (
            u64::from(desc[10]) | (u64::from(desc[11]) << 32),
            u64::from(resource[4]) | (u64::from(resource[5]) << 32),
        ),
        _ => return None,
    };
    let mut bytes = [0; 51 * 4];
    if addr == 0 || len < bytes.len() as u64 || addr.checked_add(bytes.len() as u64).is_none()
        || crate::regions::touches_taken(addr as usize, bytes.len())
        || list.defers_gpu_write(addr as usize, bytes.len())
        || !crate::host::read_into(addr as *const u8, &mut bytes)
    {
        return None;
    }
    Pose::of_bytes(&bytes)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    epoch: u64,
    frame: u64,
    write: u64,
}

struct Sample {
    stamp: Stamp,
    pose: Option<Pose>,
}

// Scope a sample to the actual host depth allocation. No pointer lookup survives
// recycling and no sample owns a resource. Only matched depths allocate a box.
#[derive(Default)]
pub(crate) struct Depth {
    writes: AtomicU64,
    last: Mutex<Option<Box<Sample>>>,
}

impl Depth {
    #[inline]
    pub(crate) fn written(&self) {
        if syncing() {
            self.writes.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn stamp(&self, epoch: u64) -> Stamp {
        Stamp { epoch, frame: crate::frame::current(), write: self.writes.load(Ordering::Relaxed) }
    }

    fn record(&self, stamp: Stamp, pose: Option<Pose>) {
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        let sample = last.get_or_insert_with(|| Box::new(Sample { stamp, pose }));
        if sample.stamp != stamp {
            **sample = Sample { stamp, pose };
        } else if sample.pose != pose {
            sample.pose = None;
        }
    }

    fn take(&self, stamp: Stamp) -> Option<Pose> {
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        let sample = last.as_mut()?;
        if stamp.write == 0 || sample.stamp != stamp {
            return None;
        }
        // Leave a tombstone against replay and conflicting resolves of the same depth.
        sample.pose.take()
    }
}

pub(crate) fn observe(list: &HostList, depth: Arc<HostTexture>, cbv: Option<Descriptor>) {
    let stamp = depth.fg_camera.stamp(super::INPUT_EPOCH.load(Ordering::Acquire));
    let pose = cbv.and_then(|view| pose(view, list));
    list.defer_host(move || depth.fg_camera.record(stamp, pose));
}

pub(super) type Pending = Arc<OnceLock<Option<Pose>>>;

pub(super) fn pending(list: &HostList, depth: &Arc<HostTexture>, epoch: u64) -> Option<Pending> {
    if !syncing() {
        return None;
    }
    let stamp = depth.fg_camera.stamp(epoch);
    let depth = depth.clone();
    let slot = Pending::default();
    let result = slot.clone();
    list.defer_host(move || {
        result.get_or_init(|| depth.fg_camera.take(stamp));
    });
    Some(slot)
}

fn dispatch_view(
    render: [u32; 2], planes: [f32; 2], fov: f32, inverted: bool, jitter: [f32; 2], pose: Option<Pose>,
) -> Option<View> {
    if render.contains(&0) || !planes.iter().all(|v| v.is_finite()) {
        return None;
    }
    let aspect = render[0] as f32 / render[1] as f32;
    let mut camera = Camera {
        matrix: std::array::from_fn(|i| std::array::from_fn(|j| f32::from(u8::from(i == j)))),
        near: planes[0], far: planes[1], fov_degrees: fov.to_degrees(), aspect,
    };
    let Some(pose) = pose else { return View::validated(&camera, planes, fov, inverted) };
    if !inverted || !jitter_matches(pose.jitter_pixels(render), jitter) {
        return None;
    }
    let mut p = pose.projection.map(|r| r.map(f64::from));
    camera.aspect = (p[1][1] / p[0][0]) as f32;
    if (camera.aspect - aspect).abs() > 0.03 * aspect {
        return None;
    }
    camera.matrix = pose.view_to_world;
    camera.matrix[3][..3].copy_from_slice(&pose.position);
    let mut view = View::validated(&camera, planes, fov, inverted)?;
    let (a, b) = (p[2][2], p[3][2]);
    let near = f64::from(view.near);
    let infinite = a.abs() <= 1e-4 && (b - near).abs() <= 1e-3 * near;
    for (i, row) in p.iter().enumerate() {
        for (j, &actual) in row.iter().enumerate() {
            let expected = view.to_clip[i][j];
            let tolerance = if expected == 0.0 { 1e-4 } else { 1e-3 * expected.abs().max(1e-3) };
            if !actual.is_finite() || ((actual - expected).abs() > tolerance && !(infinite && (i, j) == (2, 2))) {
                return None;
            }
        }
    }
    if b <= 1e-12 {
        return None;
    }
    // Canonicalize only the negligible off-axis noise accepted above so the
    // analytic inverse below is the inverse of the matrix actually sent.
    p = [[p[0][0], 0.0, 0.0, 0.0], [0.0, p[1][1], 0.0, 0.0], [0.0, 0.0, a, -1.0], [0.0, 0.0, b, 0.0]];
    view.to_clip = p;
    view.from_clip = [
        [1.0 / p[0][0], 0.0, 0.0, 0.0], [0.0, 1.0 / p[1][1], 0.0, 0.0],
        [0.0, 0.0, 0.0, 1.0 / b], [0.0, 0.0, -1.0, a / b],
    ];
    Some(view)
}

impl Inputs {
    pub(super) fn fg_view(&self) -> Option<View> {
        let pose = match mode() {
            Mode::Real => return self.camera.as_ref().and_then(|c| View::of(c, self)),
            Mode::Projection => None,
            Mode::Synced => Some((*self.synced.as_ref()?.get()?)?),
        };
        dispatch_view(self.render, self.planes, self.fov, self.depth_inverted, self.jitter, pose)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide() -> Pose {
        let view = dispatch_view([2100, 900], [0.1, 1000.0], 1.0, true, [0.0; 2], None).unwrap();
        let mut pose = Pose::from_world(super::super::single(&view.to_world), super::super::single(&view.to_clip)).unwrap();
        pose.position = [4.0, 5.0, 6.0];
        pose
    }

    #[test]
    fn selection_and_descriptor_bounds() {
        assert_eq!(parse(""), Mode::Real);
        assert_eq!(parse("unknown"), Mode::Real);
        assert_eq!(parse(" Off "), Mode::Projection);
        assert_eq!(parse("GPU"), Mode::Synced);
        assert_eq!(bindings("71883e40620a567a"), Some((152, 752)));
        assert_eq!(bindings("4031c6c05fa7ec48"), Some((144, 448)));
        assert_eq!(bindings("63381c3250b287fa"), None);
        assert_eq!(handle(32, 8, 32, 96), Some(64));
        assert_eq!(handle(32, 8, 32, 95), None);
        assert_eq!(handle(33, 8, 32, 128), None);
        assert_eq!(handle(32, u64::MAX, 32, 128), None);
        assert_eq!(handle(32, 1, 32, 128), None);
        assert!(Pose::of_bytes(&[0; 203]).is_none());
    }

    #[test]
    fn submitted_depth_cannot_reuse_a_conflicting_or_consumed_pose() {
        let depth = Depth::default();
        let stamp = Stamp { epoch: 4, frame: 21, write: 1 };
        let pose = wide();
        depth.record(stamp, Some(pose));
        assert!(depth.take(Stamp { epoch: 5, ..stamp }).is_none());
        assert!(depth.take(Stamp { write: 2, ..stamp }).is_none());
        assert!(depth.take(Stamp { frame: 22, ..stamp }).is_none());
        assert_eq!(depth.take(stamp), Some(pose));
        depth.record(stamp, Some(pose));
        assert!(depth.take(stamp).is_none());
        let next = Stamp { write: 2, ..stamp };
        depth.record(next, Some(pose));
        depth.record(next, Some(Pose { position: [0.0; 3], ..pose }));
        depth.record(next, Some(pose));
        assert!(depth.take(next).is_none());
    }

    #[test]
    fn synced_matches_wide_aspect_jitter_and_reverse_depth() {
        let mut pose = wide();
        let resolve = |p| dispatch_view([2100, 900], [1000.0, 0.1], 1.0, true, [0.0; 2], Some(p));
        let view = resolve(pose).unwrap();
        assert_eq!(view.to_world[3], [4.0, 5.0, 6.0, 1.0]);
        assert!(dispatch_view([1600, 900], [0.1, 1000.0], 1.0, true, [0.0; 2], Some(pose)).is_none());
        assert!(dispatch_view([0, 900], [0.1, 1000.0], 1.0, true, [0.0; 2], None).is_none());
        assert!(dispatch_view([2100, 900], [0.1, 1000.0], 1.0, false, [0.0; 2], Some(pose)).is_none());
        assert!(resolve(Pose { jitter: [0.001, 0.0], ..pose }).is_none());
        pose.projection[2][2] = 0.0;
        pose.projection[3][2] = 0.1;
        let infinite = resolve(pose).unwrap();
        for (row, values) in infinite.clip_to_clip_of(&infinite).iter().enumerate() {
            for (col, value) in values.iter().enumerate() {
                assert!((value - f64::from(u8::from(row == col))).abs() < 1e-8);
            }
        }
        pose.projection[3][2] = 0.2;
        assert!(resolve(pose).is_none());
    }
}
