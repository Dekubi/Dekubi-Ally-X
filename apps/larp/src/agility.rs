//! Microsoft's Agility SDK runtime for the host device.
//!
//! The D3D12 loader reads two data exports of the program,
//! `D3D12SDKVersion` and `D3D12SDKPath`, and loads that version's
//! `D3D12Core.dll` (and `d3d12SDKLayers.dll`, the debug layer of the same
//! version) from the path, relative to the program, in place of the
//! system's. `build.rs` exports them. The layer needs it for buffer views
//! by byte offset (`larp_gpu` `byteviews`): the system's runtime of
//! Windows 11 24H2 has no `ID3D12Device15`.
//!
//! MSVC delays the first D3D12 import so the runner can request the system
//! runtime without editing D3D12 files. Based on the pre-merge Dekubi and
//! Larp More Better 0.8.1/0.9.0 startup paths. Keep our packaged SDK pin.

use std::sync::atomic::{AtomicU32, Ordering};

/// Writable DWORD exported to the D3D12 loader. Only startup changes it.
#[unsafe(no_mangle)]
#[used]
pub static D3D12SDKVersion: AtomicU32 = AtomicU32::new(620);

fn read_core(path: &std::path::Path) -> Option<Vec<u8>> {
    use std::io::Read;
    const MAX: u64 = 32 * 1024 * 1024;
    let file = std::fs::File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || !(1..=MAX).contains(&meta.len()) {
        return None;
    }
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(meta.len() as usize).ok()?;
    file.take(meta.len()).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 == meta.len()).then_some(bytes)
}

/// Read only version metadata. Windows still validates the runtime itself.
fn agility_version(dll: &[u8]) -> Option<u32> {
    // VS_FIXEDFILEINFO signature and structure version, then dwFileVersionMS.
    let signature = [0xbd, 0x04, 0xef, 0xfe, 0, 0, 1, 0];
    memchr::memmem::find_iter(dll, &signature).find_map(|at| {
        let most = u32::from_le_bytes(dll.get(at + 8..at + 12)?.try_into().ok()?);
        (most >> 16 == 1 && most & 0xffff >= 600).then_some(most & 0xffff)
    })
}

/// Use the existing bounded PE reader. Forwarders and Wine's code stubs
/// are not data exports. Do not load a DLL just to discover its version.
fn exported_sdk_version(dll: &[u8]) -> Option<u32> {
    let image = larp_pe::ImageInfo::parse(dll).ok()?;
    let rva = image.exports.iter().find(|e| e.name.as_deref() == Some("D3D12SDKVersion"))?.rva?;
    let at = image.rva_to_file_offset(rva)?;
    let end = rva.checked_add(3)?;
    let section = image.sections.iter().find(|s| {
        rva >= s.rva && end - s.rva < s.file_size
    })?;
    if !image.is_dll() || section.characteristics & 0x2000_0000 != 0
        || image.rva_to_file_offset(end)? != at.checked_add(3)?
    {
        return None;
    }
    let version = u32::from_le_bytes(dll.get(at as usize..at as usize + 4)?.try_into().ok()?);
    (4..10_000).contains(&version).then_some(version)
}

#[cfg(windows)]
fn system_version() -> Option<u32> {
    use std::os::windows::ffi::OsStringExt;
    let mut buf = [0_u16; 32768];
    // SAFETY: a writable buffer of the specified number of UTF-16 code units.
    let len = unsafe {
        windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32)
    } as usize;
    if len == 0 || len >= buf.len() {
        return None;
    }
    let dir = std::path::PathBuf::from(std::ffi::OsString::from_wide(&buf[..len]));
    exported_sdk_version(&read_core(&dir.join("D3D12Core.dll"))?)
}

fn system_requested(value: &str) -> bool {
    matches!(value.trim().to_ascii_lowercase().as_str(), "0" | "off" | "system")
}

fn selection(force_system: bool, pinned: u32, bundled: Option<u32>, system: impl FnOnce() -> Option<u32>) -> u32 {
    if !force_system && bundled == Some(pinned) {
        return pinned;
    }
    // As in the earlier runner, request the oldest Agility version if the
    // OS version is unavailable. Never adopt another app-local version.
    system().unwrap_or(4)
}

#[cfg(windows)]
pub fn choose() {
    let force_system = std::env::var("LARP_AGILITY").is_ok_and(|v| system_requested(&v));
    let pinned = D3D12SDKVersion.load(Ordering::Relaxed);
    let bundled = if force_system {
        None
    } else {
        std::env::current_exe().ok()
            .and_then(|exe| read_core(&exe.parent()?.join("D3D12").join("D3D12Core.dll")))
            .and_then(|dll| agility_version(&dll))
    };
    let requested = selection(force_system, pinned, bundled, system_version);
    if !force_system && bundled == Some(pinned) {
        return;
    }
    // SAFETY: the module name is static and terminated. This is a query only.
    let loaded = unsafe {
        windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(windows_sys::w!("d3d12.dll"))
    };
    if !loaded.is_null() {
        eprintln!("D3D12 was loaded before runtime selection. Cannot request the system runtime.");
        return;
    }
    D3D12SDKVersion.store(requested, Ordering::Release);
    eprintln!("D3D12 system runtime requested (SDK {requested}, forced={force_system}, local SDK={bundled:?})");
}

/// A pointer to a constant string, as the export is declared in C
/// (`const char*`).
#[repr(transparent)]
pub struct Path(*const u8);
// SAFETY: it points to a constant.
unsafe impl Sync for Path {}

#[unsafe(no_mangle)]
#[used]
pub static D3D12SDKPath: Path = Path(c".\\D3D12\\".as_ptr().cast());

#[cfg(test)]
mod tests {
    use super::*;

    /// A file version `1.<sdk>.2.0` as `VS_FIXEDFILEINFO` holds it.
    fn fixed(major: u32, minor: u32) -> Vec<u8> {
        let mut bytes = vec![0u8; 32];
        bytes.extend_from_slice(&0xFEEF_04BD_u32.to_le_bytes());
        bytes.extend_from_slice(&0x0001_0000_u32.to_le_bytes());
        bytes.extend_from_slice(&((major << 16) | minor).to_le_bytes());
        bytes.extend_from_slice(&0x0002_0000_u32.to_le_bytes());
        bytes
    }

    #[test]
    fn agility_runtimes_are_read_by_their_file_version() {
        assert_eq!(agility_version(&fixed(1, 620)), Some(620));
        assert_eq!(agility_version(&fixed(1, 614)), Some(614));
    }

    #[test]
    fn a_system_file_version_is_no_agility_runtime() {
        assert_eq!(agility_version(&fixed(10, 0)), None);
        assert_eq!(agility_version(b"no version here"), None);
    }

    #[test]
    fn a_file_that_is_no_pe_exports_no_version() {
        assert_eq!(exported_sdk_version(&[0u8; 256]), None);
        assert_eq!(exported_sdk_version(b"MZ"), None);
    }

    #[test]
    fn only_the_pinned_bundle_is_selected_and_the_system_override_wins() {
        const PIN: u32 = 620;
        assert_eq!(selection(false, PIN, Some(PIN), || panic!()), PIN);
        for local in [None, Some(614), Some(621)] {
            assert_eq!(selection(false, PIN, local, || Some(613)), 613);
        }
        for text in ["0", " OFF ", "System"] {
            assert!(system_requested(text));
        }
        assert!(!system_requested("auto"));
        assert_eq!(selection(true, PIN, Some(PIN), || Some(609)), 609);
        assert_eq!(selection(true, PIN, Some(PIN), || None), 4);
        let mut truncated = fixed(1, PIN);
        truncated.truncate(43);
        assert_eq!(agility_version(&truncated), None);
    }
}
