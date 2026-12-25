//! What the title's hooked functions call first (`larp_loader::queue_hook`,
//! `settings_hook`, `camera_hook`), and the start of the cheats' check.
//! Ported from Dekubi-Ally-X (GPL-3.0-or-later).

/// What the title's task-queue function calls first. Must not unwind.
pub extern "system" fn title_queue_hook(phase: i32, closure: usize) {
    crate::title_cheats::queue_point(phase, closure);
}

/// What the title's settings update calls first, on the game's update
/// thread: runs the Cheats tab's waiting clicks there. Must not unwind.
pub extern "system" fn title_settings_hook(manager: *mut u8) {
    let _ = manager;
    let _ = std::panic::catch_unwind(crate::title_cheats::update_point);
}

/// What the title's script interpreter calls first (`larp_loader::script_hook`). Must not unwind.
pub extern "system" fn title_script_hook() {
    crate::title_cheats::script_point();
}

/// What the title's camera viewport builder calls first: live FOV override
/// and Free-Cam. Must not unwind.
pub extern "system" fn title_camera_hook(cam_frame: *mut u8, cam_mgr: usize, viewport: usize) {
    crate::title_cheats::camera_point(cam_frame, cam_mgr, viewport);
    // Frame Warp: the camera handed over now, by its Forward row (`camFrame` +0x10).
    if !cam_frame.is_null() && larp_gpu::framewarp::active() {
        // SAFETY: the title passes its live `camFrame`; +0x10..+0x1c is its Forward vector.
        let f = unsafe { cam_frame.add(0x10).cast::<[f32; 3]>().read_unaligned() };
        larp_gpu::framewarp::note_handed_camera(f);
    }
}

/// Publishes the camera hook's install status to the overlay's feed.
pub fn sync_camera_hook_state() {
    crate::title_cheats::sync_camera_hook_state();
}

/// Starts the cheats' check of the title image at `base`.
pub fn start(base: usize) {
    crate::title_cheats::start(base);
}
