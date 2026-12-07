//! D3D12.X on host D3D12.
//!
//! D3D12.X records commands from code inlined into the title, which writes
//! packets into the command list while its put pointer is below a limit and
//! calls the list's method otherwise. Our lists keep the limits at zero, so
//! every command arrives here as a call, to be run on host D3D12. The
//! title's GPU addresses are CPU addresses (console memory is unified).
//!
//! [`device`] is the device object titles create, [`dxgi`] its adapter side,
//! [`resource`] heaps and resources, [`fence`] fences, [`queue`] command
//! queues, [`list`] command allocators and lists, [`descriptor`]
//! descriptor heaps, [`root`] root signatures, [`query`] query heaps,
//! [`signature`] command signatures, [`pipeline`] pipeline states,
//! [`frame`] frame pacing, [`object`] what all console graphics objects
//! share, [`console`] which console model the title sees. Planned:
//! `present` (swap chain).

// Helpers kept from VIctory-NVIDIA that only diagnostics builds or switched-off
// paths call (imported in the 0.1.36 rebase).
#![cfg_attr(not(feature = "diagnostics"), allow(dead_code))]

#[cfg(windows)]
mod ahead;
#[cfg(windows)]
mod alias_rt;
mod ambient;
#[cfg(windows)]
pub mod anr_fg;
#[cfg(windows)]
mod barstat;
#[cfg(all(windows, feature = "diagnostics"))]
mod capture;
mod cardmem;
#[cfg(windows)]
mod cardmeter;
pub mod cheats_feed;
#[cfg(windows)]
mod compose;
pub mod console;
#[cfg(all(windows, feature = "diagnostics"))]
mod copystat;
#[cfg(windows)]
mod mirror;
#[cfg(windows)]
mod pagebuf;
mod poolheap;
#[cfg(windows)]
pub mod screenshot;
#[cfg(windows)]
pub mod xess_fg;

/// mimalloc instead of the Windows heap: our threads make and free many
/// small blocks a frame (lists, steps, tables). Diagnostics builds count
/// every block over it (`copystat`'s `Counting`). After HotScarlett (GPL-3.0),
/// which measured it with fat LTO; mimalloc is MIT.
#[cfg(not(all(windows, feature = "diagnostics")))]
#[global_allocator]
static HEAP: mimalloc::MiMalloc = mimalloc::MiMalloc;
#[cfg(windows)]
mod cores;
pub mod descriptor;
pub mod device;
#[cfg(windows)]
mod draw;
pub mod dxgi;
#[cfg(windows)]
pub mod dxr;
#[cfg(windows)]
mod external;
#[cfg(all(windows, feature = "diagnostics"))]
mod faultbook;
#[cfg(windows)]
mod fileback;
#[cfg(all(windows, feature = "diagnostics"))]
mod memprobe;
/// Configure optional file-backed CPU mirrors before the GPU is initialised.
/// The caller must validate this absolute folder with `ensure_outside_repo`.
/// Only submission-owned two-sided copies use it; no file is imported by D3D12.
#[cfg(windows)]
pub fn cpu_mirror_files(folder: std::path::PathBuf) -> std::io::Result<()> {
    shadow::cpu_mirror_files(folder)
}
#[cfg(all(windows, feature = "diagnostics"))]
mod book;
pub mod fence;
pub mod frame;
#[cfg(windows)]
mod gpudetile;
#[cfg(windows)]
pub mod heap_hooks;
#[cfg(windows)]
mod heap_marks;
// shortcut: no caller until heapfeed Stage 2b/3/4 land, then drop the allow.
#[allow(dead_code)]
pub mod heapfeed;
#[cfg(windows)]
mod host;
/// Dekubi X: the frame rate and video memory for the overlay and run summary.
pub mod stats;
#[cfg(windows)]
pub use host::{LauncherItem, launcher_items, settings_pad_capture, settings_pad_key};
/// Controller access to the in-process settings menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsPadMode {
    Off,
    MenuOnly,
    StickShortcut,
}

#[cfg(windows)]
pub fn settings_pad_mode() -> SettingsPadMode {
    static MODE: std::sync::OnceLock<SettingsPadMode> = std::sync::OnceLock::new();
    *MODE.get_or_init(|| match std::env::var("DEKUBI_MENU_PAD").as_deref() {
        Ok("menu") => SettingsPadMode::MenuOnly,
        Ok("1") => SettingsPadMode::StickShortcut,
        _ => SettingsPadMode::Off,
    })
}
/// The F1 settings menu is shown (`host/menu.rs`): the title gets no keyboard meanwhile
/// (read by the input module).
pub static SETTINGS_MENU_OPEN: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
/// Counts the times F1's KEY BINDINGS wrote the mouse and keyboard bindings file: the input
/// module reads the file again when it changes.
pub static MNK_BINDINGS_CHANGED: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(0);
/// Accumulated `WM_MOUSEWHEEL` delta (`WHEEL_DELTA = 120` per notch) while [`SETTINGS_MENU_OPEN`]
/// is true (pushed by the window procedure, drained by `host/menu.rs`).
pub static SETTINGS_MENU_WHEEL: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

/// Accumulates a `WM_MOUSEWHEEL` delta for the F1 settings menu when it is open.
pub fn push_settings_menu_wheel(delta: i16) {
    if SETTINGS_MENU_OPEN.load(std::sync::atomic::Ordering::Relaxed) {
        SETTINGS_MENU_WHEEL.fetch_add(i32::from(delta), std::sync::atomic::Ordering::Relaxed);
    }
}

/// Drains whole wheel notches (`delta / 120`, keeping any sub-notch remainder) queued for the F1
/// settings menu. Positive values scroll up (away from the user); negative values scroll down.
pub fn take_settings_menu_wheel_notches() -> i32 {
    const WHEEL_DELTA: i32 = 120;
    let mut cur = SETTINGS_MENU_WHEEL.load(std::sync::atomic::Ordering::Relaxed);
    loop {
        let notches = cur / WHEEL_DELTA;
        if notches == 0 {
            return 0;
        }
        let rem = cur % WHEEL_DELTA;
        match SETTINGS_MENU_WHEEL.compare_exchange_weak(
            cur,
            rem,
            std::sync::atomic::Ordering::Relaxed,
            std::sync::atomic::Ordering::Relaxed,
        ) {
            Ok(_) => return notches,
            Err(actual) => cur = actual,
        }
    }
}
#[cfg(windows)]
mod hlsl;
/// Hardware ray tracing (`DEKUBI_HW_RT=1`): DXR 1.1 structures for the
/// title's `XboxBvhBuilder` calls (`ally-hle`'s `xboxbvh` module).
#[cfg(windows)]
pub mod hwrt;
#[cfg(windows)]
mod indirect;
#[cfg(windows)]
mod inplace;
mod mesh_rest;
#[cfg(windows)]
mod port;

/// Whether renderer port 1 (`DEKUBI_PORT_CONSTANTS`) is on, as the GPU side
/// decides it (unset: on, except on Ampere cards). The runtime's memory side
/// asks this, so both halves agree (xmem arranges the 32-bit heap's pages
/// only when the port will open it).
#[cfg(windows)]
pub fn port_constants_on() -> bool {
    port::on()
}
mod compilemem;
mod fetchmem;
mod hot;
#[cfg(windows)]
mod land;
pub mod list;
mod memguard;
#[cfg(windows)]
mod memory;
pub mod object;
#[cfg(windows)]
mod pairmiss;
#[cfg(windows)]
mod picked;
pub mod pipeline;
#[cfg(windows)]
mod pool;
#[cfg(all(windows, feature = "diagnostics"))]
mod popwatch;
#[cfg(windows)]
mod port_cbv;
#[cfg(windows)]
mod primitive;
#[cfg(windows)]
pub mod procmem;
pub mod query;
pub mod queue;
#[cfg(all(windows, feature = "diagnostics"))]
pub mod replay;
#[cfg(windows)]
mod residency;
pub mod resource;
pub mod root;
#[cfg(windows)]
mod safecopy;
#[cfg(windows)]
mod sampled;
#[cfg(windows)]
mod sampler;
pub mod save_share;
#[cfg(windows)]
pub mod shader_cache;
#[cfg(windows)]
mod shadow;
pub mod signature;
#[cfg(windows)]
pub mod start_notice;
#[cfg(windows)]
pub mod streamline;
mod switch;
#[cfg(windows)]
mod tiles;
#[cfg(windows)]
pub mod upscale_fallback;
// Also in builds with the `ab` feature alone (A/B in a release build).
#[cfg(all(windows, any(feature = "diagnostics", feature = "ab")))]
mod ab;

/// Whether `switch` is on now, if `DEKUBI_AB` names it (switches another
/// crate reads, as `ally-hle` the title's processors).
#[cfg(all(windows, any(feature = "diagnostics", feature = "ab")))]
pub fn ab_pick(switch: &str) -> Option<bool> {
    ab::pick(switch)
}

/// `hook` is told each change of a switch `DEKUBI_AB` names, after it changed.
#[cfg(all(windows, any(feature = "diagnostics", feature = "ab")))]
pub fn ab_on_change(hook: fn(&str, bool)) {
    ab::on_change(hook);
}
#[cfg(all(windows, feature = "diagnostics"))]
mod facewatch;
#[cfg(windows)]
mod tdr;
#[cfg(windows)]
mod texback;
#[cfg(windows)]
mod texheap;
// shortcut: no caller until heapfeed Stage 2 lands, then drop the allow.
#[allow(dead_code)]
mod staging;
#[cfg(windows)]
mod texture;
pub mod timeline;
#[cfg(windows)]
pub mod titlewrite;
#[cfg(windows)]
mod upload;
#[cfg(windows)]
mod watch;

pub use host::log_defrag_counters;
#[cfg(windows)]
pub use host::on_failure;

/// Drops spare D3D12 upload scratch buffers to reclaim Windows committed memory.
/// Returns the bytes freed; call before retrying a failed [`VirtualAlloc(MEM_COMMIT)`].
#[cfg(windows)]
pub use host::trim_spare_chunks;
/// Reserves the address space for memory shaders read by address; call it
/// first thing, before the process's other allocations can fill [4 GiB, 2^37).
#[cfg(windows)]
pub use upload::reserve_space as reserve_upload_space;

/// Whether `switch` is on now, if it is one of those `DEKUBI_AB` turns on and
/// off while the title runs (`ab`).
#[cfg(all(windows, any(feature = "diagnostics", feature = "ab")))]
pub fn switched(switch: &str) -> Option<bool> {
    ab::pick(switch)
}

/// What the frame is at (`copystat::phase`), for the sampling profiler.
#[cfg(all(windows, feature = "diagnostics"))]
pub fn frame_phase() -> u32 {
    copystat::phase()
}

/// For a run of the title, not for the tools: the process on the cores with the larger
/// last-level cache, where a processor has them on one half (`DEKUBI_CACHE_CORES`).
#[cfg(windows)]
pub fn place_process() {
    cores::place_process();
}

/// For a thread of another crate below the frame's in priority (DirectStorage's): on the
/// half the process was not placed on ([`place_process`]); nothing where it was not.
#[cfg(windows)]
pub fn keep_off_the_frames_cores(what: &str) {
    cores::keep_off_the_frames_cores(what);
}

/// The logical processors [`keep_off_the_frames_cores`] leaves a thread on.
pub fn off_the_frames_cores() -> usize {
    #[cfg(windows)]
    {
        cores::off_the_frames_cores()
    }
    #[cfg(not(windows))]
    {
        std::thread::available_parallelism().map_or(4, |n| n.get())
    }
}

/// Frames the title has begun (its frame waits that ended), for logs.
pub fn frames_begun() -> u64 {
    frame::current()
}

/// When the first frame of 500 draws or more was presented: the world, past
/// the menus and loading screens (the same test as `DEKUBI_CAPTURE_WORLD`).
/// Scripted keys count from it with `DEKUBI_KEYS_FROM=world`.
pub fn world_since() -> Option<std::time::Instant> {
    WORLD_SINCE.get().copied()
}

static WORLD_SINCE: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

/// At a present: the draws run on the host so far.
#[cfg(windows)]
pub(crate) fn world_frame(drawn: u64) {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    static LAST: AtomicU64 = AtomicU64::new(0);
    let before = LAST.swap(drawn, Relaxed);
    // `DEKUBI_FRAME_INTERVAL_DRAWS`: the clock by the frame's draws.
    crate::frame::frame_drew(drawn.saturating_sub(before));
    if WORLD_SINCE.get().is_none()
        && world_reached(before, drawn)
        && WORLD_SINCE.set(std::time::Instant::now()).is_ok()
    {
        tracing::info!(
            frames = frames_begun(),
            "the world: the first frame of 500 draws or more"
        );
    }
}

/// Whether a frame that ran the draws from `before` to `drawn` is one of the world's.
fn world_reached(before: u64, drawn: u64) -> bool {
    drawn.saturating_sub(before) >= 500
}

#[cfg(windows)]
pub use inplace::{
    title_memory_freeing, title_memory_section, title_memory_section_gone, title_memory_view,
};
pub use poolheap::{
    MappedPages as PoolMappedPages, mapped_pages_from as pool_mapped_pages_from,
    reserved as pool_reserved,
};
#[cfg(windows)]
pub use shadow::{
    title_memory_gpu_readonly, title_memory_gpu_writable, title_memory_is_write_combined,
    title_memory_protection, title_memory_write_combined,
};
#[cfg(windows)]
pub use watch::{
    Remapping, SoftViews, kernel_writing, soft_view_guards,
    stream_written as stream_memory_written, title_memory_allocated, title_memory_by_range,
    title_memory_freed, title_memory_made_real, title_memory_notes_gathered, title_memory_reading,
    title_memory_reading_of, title_memory_reading_of_now, title_memory_remapped,
    title_memory_remapping, title_memory_remapping_of, title_memory_splitting,
    title_memory_unmapping, title_memory_written, title_placeholder_reserved, use_lazy_views,
    use_soft_views, writing as kernel_will_write,
};

#[doc(hidden)]
pub use watch::set_range_lock;

#[cfg(test)]
mod world_tests {
    #[test]
    fn a_frame_of_500_draws_is_the_world() {
        assert!(!super::world_reached(0, 499));
        assert!(super::world_reached(0, 500));
        assert!(super::world_reached(10_000, 10_600));
        // A counter that went back (never expected) is not a world frame.
        assert!(!super::world_reached(10_000, 20));
    }
}
