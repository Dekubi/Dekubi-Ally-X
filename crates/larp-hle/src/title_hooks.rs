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

/// What the settings manager's per-frame update condition calls first (larp's
/// `frame_settings_mgr_needs_update` hook): the Cheats tab's clicks and ticks in the world.
#[cfg(all(windows, target_arch = "x86_64"))]
pub fn frame_ask_point() {
    crate::title_cheats::frame_ask_point();
}

/// What the title's script interpreter calls first (`larp_loader::script_hook`). Must not unwind.
pub extern "system" fn title_script_hook() {
    crate::title_cheats::script_point();
}

/// What the title's camera viewport builder calls first: live FOV override
/// and Free-Cam. Must not unwind.
pub extern "system" fn title_camera_hook(cam_frame: *mut u8, cam_mgr: usize, viewport: usize) {
    crate::title_cheats::camera_point(cam_frame, cam_mgr, viewport);
}

/// Publishes the camera hook's install status to the overlay's feed.
pub fn sync_camera_hook_state() {
    crate::title_cheats::sync_camera_hook_state();
}

/// Starts the cheats' check of the title image at `base`.
pub fn start(base: usize) {
    crate::title_cheats::start(base);
}
