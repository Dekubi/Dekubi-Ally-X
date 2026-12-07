//! Our implementation of the Xbox system API surface.
//!
//! A title imports from three kinds of DLLs, and each gets its own policy:
//!
//! | kind | examples | handled by |
//! |------|----------|------------|
//! | Windows API sets the console shares with PC | `api-ms-win-core-synch-*`, `ws2_32.dll` | host pass-through, overridden here where console behaviour differs (paths, memory) |
//! | console-only system APIs | `xgameruntime.dll`, `xmem.dll`, `d3d12_xs.dll` | implemented here, in [`modules`] |
//! | anything else | | an unimplemented-import stub from the loader |
//!
//! Resolution order for every import: an implementation in [`modules`],
//! then the host if [`HostPolicy`] allows that DLL, then `Missing`.

/// Asserts a struct's size and field offsets: the numbers a C++ probe
/// prints for the struct titles pass
/// (`sizeof`/`offsetof`).
#[cfg(test)]
macro_rules! assert_layout {
    ($t:ty, $size:expr, { $($field:ident: $offset:expr),* $(,)? }) => {{
        assert_eq!(::core::mem::size_of::<$t>(), $size, "size of {}", stringify!($t));
        $(
            assert_eq!(
                ::core::mem::offset_of!($t, $field),
                $offset,
                "{}.{}",
                stringify!($t),
                stringify!($field)
            );
        )*
    }};
}

mod host;
mod image_watch;
#[cfg(all(windows, target_arch = "x86_64"))]
mod title_cheats;

/// What the title's task-queue function calls first (`ally_loader::queue_hook`).
/// Must not unwind.
#[cfg(windows)]
pub extern "system" fn title_queue_hook(phase: i32, closure: usize) {
    #[cfg(target_arch = "x86_64")]
    title_cheats::queue_point(phase, closure);
    #[cfg(not(target_arch = "x86_64"))]
    let _ = (phase, closure);
}

/// What the title's settings update calls first (`ally_loader::settings_hook`),
/// on the game's update thread: runs the Cheats tab's waiting clicks there.
/// Must not unwind.
#[cfg(windows)]
pub extern "system" fn title_settings_hook(manager: *mut u8) {
    let _ = manager;
    #[cfg(target_arch = "x86_64")]
    let _ = std::panic::catch_unwind(title_cheats::update_point);
}

/// What the title's per-frame camera viewport builder calls first
/// (`ally_loader::camera_hook`): live FOV override and Free-Cam. Must not unwind.
#[cfg(windows)]
pub extern "system" fn title_camera_hook(cam_frame: *mut u8, cam_mgr: usize, viewport: usize) {
    #[cfg(target_arch = "x86_64")]
    title_cheats::camera_point(cam_frame, cam_mgr, viewport);
    #[cfg(not(target_arch = "x86_64"))]
    let _ = (cam_frame, cam_mgr, viewport);
}

/// Publishes the live camera hook install status to the overlay feed after
/// `ally_loader::camera_hook::apply_asked` runs.
#[cfg(windows)]
pub fn sync_camera_hook_state() {
    #[cfg(target_arch = "x86_64")]
    title_cheats::sync_camera_hook_state();
}
#[cfg(windows)]
pub use ally_gpu::cpu_mirror_files;
#[cfg(windows)]
pub use ally_gpu::frame::decline_coupled_interval;
#[cfg(all(windows, feature = "diagnostics"))]
pub use ally_gpu::frame_phase;
pub use ally_gpu::frames_begun;

pub mod awake;
pub mod modules;
#[cfg(windows)]
pub mod mousehook;
mod registry;
pub mod runtime;

pub use ally_gpu::console;
/// The title's acceleration-structure builder, watched for sizes answered
/// at its call (`DEKUBI_BVH_SIZE_ANSWER`).
#[cfg(windows)]
pub use ally_gpu::dxr;
#[cfg(all(windows, feature = "diagnostics"))]
pub use ally_gpu::replay;
#[cfg(windows)]
pub use ally_gpu::reserve_upload_space;
pub use ally_gpu::save_share;
/// Lines the start adds to the notice at the top of the picture.
#[cfg(windows)]
pub use ally_gpu::start_notice;
/// DLSS and frame generation (`DEKUBI_DLSS`, `DEKUBI_FRAMEGEN`).
#[cfg(windows)]
pub use ally_gpu::streamline;
pub use host::HostPolicy;
pub use registry::{HleExport, HleModule, registry};

#[cfg(windows)]
pub use ally_gpu::heap_hooks;
#[cfg(windows)]
pub use ally_gpu::pipeline::known as known_pipelines;

use ally_loader::{ImportResolver, Provenance, Resolution};
use ally_pe::ImportSymbol;

/// Resolves a title's imports against our runtime and the host.
#[derive(Debug, Default)]
pub struct HleResolver {
    pub host: HostPolicy,
}

impl HleResolver {
    pub fn new(host: HostPolicy) -> Self {
        HleResolver { host }
    }

    /// Where an import would come from, without binding anything.
    pub fn classify(&self, dll: &str, symbol: &ImportSymbol) -> Option<Provenance> {
        match self.resolve(dll, symbol) {
            Resolution::Found { provenance, .. } => Some(provenance),
            Resolution::Missing => None,
        }
    }
}

impl ImportResolver for HleResolver {
    fn resolve(&self, dll: &str, symbol: &ImportSymbol) -> Resolution {
        // Ordinal imports look up `#n`.
        if let Some(address) = registry::lookup(dll, &symbol.to_string()) {
            return Resolution::Found {
                address,
                provenance: Provenance::Hle,
            };
        }
        match self.host.resolve(dll, symbol) {
            Some(address) => Resolution::Found {
                address,
                provenance: Provenance::Host,
            },
            None => Resolution::Missing,
        }
    }
}

// The registry is code-only, so the "Missing" outcome can be checked on any
// host; host pass-through itself needs Windows.
#[cfg(test)]
mod tests {
    use super::*;

    fn name(n: &str) -> ImportSymbol {
        ImportSymbol::Name {
            hint: 0,
            name: n.into(),
        }
    }

    #[test]
    fn console_api_resolves_to_hle() {
        let r = HleResolver::new(HostPolicy::none());
        assert_eq!(
            r.classify("XGameRuntime.dll", &name("XGameRuntimeInitialize")),
            Some(Provenance::Hle)
        );
    }

    #[test]
    fn strict_policy_reports_missing() {
        let r = HleResolver::new(HostPolicy::none());
        assert_eq!(
            r.classify("api-ms-win-core-synch-l1-1-0.dll", &name("Sleep")),
            None
        );
    }

    /// ExitProcess is an exit a title can reach without the CRT's exit:
    /// it must be ours, so the loader's process-detach notices run before
    /// the host ends the process.
    #[test]
    fn exit_process_resolves_to_our_export() {
        let r = HleResolver::default();
        for dll in [
            "kernel32.dll",
            "kernelbase.dll",
            "api-ms-win-core-processthreads-l1-1-0.dll",
        ] {
            assert_eq!(
                r.classify(dll, &name("ExitProcess")),
                Some(Provenance::Hle),
                "{dll}"
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn shared_api_sets_pass_through_to_host() {
        let r = HleResolver::default();
        assert_eq!(
            r.classify("api-ms-win-core-synch-l1-2-0.dll", &name("Sleep")),
            Some(Provenance::Host)
        );
        // Console-only DLLs never pass through.
        assert_eq!(
            r.classify("xmem.dll", &name("XMemSetAllocationHooks")),
            None
        );
    }

    #[cfg(windows)]
    #[test]
    fn overrides_win_over_host() {
        let r = HleResolver::default();
        assert_eq!(
            r.classify(
                "api-ms-win-core-libraryloader-l1-2-0.dll",
                &name("GetModuleHandleW")
            ),
            Some(Provenance::Hle)
        );
    }

    // #510: the RPC runtime's GUID calls are ours, so the DLL itself stays
    // outside the host policy (its own `ws2_32` imports would be a network
    // path `modules::net` never sees).
    #[test]
    fn the_rpc_runtime_is_implemented_here() {
        let r = HleResolver::new(HostPolicy::none());
        for call in [
            "UuidCreate",
            "UuidCreateSequential",
            "UuidFromStringA",
            "UuidFromStringW",
            "UuidToStringA",
            "UuidToStringW",
            "RpcStringFreeA",
            "RpcStringFreeW",
        ] {
            assert_eq!(
                r.classify("rpcrt4.dll", &name(call)),
                Some(Provenance::Hle),
                "{call}"
            );
        }
        // A call we do not implement is not passed to the host either.
        assert_eq!(r.classify("rpcrt4.dll", &name("RpcServerRegisterIf")), None);
    }
}
