//! Dekubi's in-game layer hooks: the title's task queue, settings update and
//! camera viewport builder call the cheats' code first
//! (`larp_loader::{queue_hook, settings_hook, camera_hook}`), and the cheats'
//! check of the title's bytes starts. Ported from Dekubi-Ally-X
//! (GPL-3.0-or-later).
//!
//! Each hook compares the title's bytes first and leaves another build alone.
//! The task-queue hook is skipped when `DEKUBI_MOD_DLL` is set (see
//! `larp_loader::queue_hook::decide`).

/// Installs the hooks in the image at `base`; call before the title runs.
pub fn install(image: &larp_loader::LoadedImage) {
    let base = image.base();
    let size = image.info().size_of_image as usize;
    // SAFETY: the mapped title image of `size` bytes at `base`; no title thread runs
    // yet; the callbacks are our own `extern "system"` functions that never unwind.
    unsafe {
        larp_loader::queue_hook::apply_asked(
            base,
            size,
            larp_hle::title_hooks::title_queue_hook as *const () as usize,
        );
        // A diagnostics build already detours the settings update (`hooks::settings_updated`),
        // which calls the cheats' hook itself: a second patch would not match its bytes.
        #[cfg(not(feature = "diagnostics"))]
        larp_loader::settings_hook::apply_asked(
            base,
            size,
            larp_hle::title_hooks::title_settings_hook as *const () as usize,
        );
        larp_loader::camera_hook::apply_asked(
            base,
            size,
            larp_hle::title_hooks::title_camera_hook as *const () as usize,
        );
    }
    larp_hle::title_hooks::sync_camera_hook_state();
    larp_hle::title_hooks::start(base);
}
