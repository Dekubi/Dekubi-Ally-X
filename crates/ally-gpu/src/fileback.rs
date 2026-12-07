//! Owned CPU bytes backed by a temporary file. The optional CPU sides of
//! two-sided GPU buffers can otherwise add several GiB of private commit.
//! These mappings are never imported into D3D12;
//! submission snapshots still carry the bytes the GPU consumes. The caller
//! validates the destination with the asset-policy guard before using it.

use std::fs::File;
use std::io;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, PAGE_READWRITE,
    UnmapViewOfFile,
};

pub(crate) struct MappedStorage {
    at: MEMORY_MAPPED_VIEW_ADDRESS,
    // Unmapped before this handle closes and deletes the temporary file.
    _file: File,
}

/// Free space a new mirror file must leave on its drive (`Darner 8da0f87`,
/// GPL-3.0) so growing CPU mirrors never starve pipeline library saves or logs.
const ROOM_LEFT: u64 = 4 << 30;

fn room_left() -> u64 {
    if cfg!(test) { 0 } else { ROOM_LEFT }
}

fn leaves_room(free: u64, len: u64, room: u64) -> bool {
    free.checked_sub(len).is_some_and(|left| left >= room)
}

fn disk_space_path(folder: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Component, Prefix};
    let mut wide: Vec<u16> = folder.as_os_str().encode_wide().collect();
    let unc = matches!(
        folder.components().next(),
        Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..))
    );
    let separator = u16::from(b'\\');
    if unc && wide.last() != Some(&separator) {
        wide.push(separator);
    }
    wide.push(0);
    wide
}

fn free_bytes(folder: &Path) -> Option<u64> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide = disk_space_path(folder);
    let mut free = 0u64;
    // SAFETY: NUL-terminated UTF-16 path and valid out pointer.
    (unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    } != 0)
        .then_some(free)
}

fn room_for(folder: &Path, len: u64, room: u64) -> io::Result<()> {
    let Some(free) = free_bytes(folder) else {
        return Ok(());
    };
    if leaves_room(free, len, room) {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::StorageFull,
        format!(
            "{} MiB free on drive: a {} MiB mirror file would leave less than {} MiB",
            free >> 20,
            len >> 20,
            room >> 20
        ),
    ))
}

/// Removes unheld leftover mirror files from previous crashed/reset runs.
pub(crate) fn remove_leftovers(folder: &Path) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let _ = std::fs::remove_file(entry.path());
    }
}

impl MappedStorage {
    pub(crate) fn new(folder: &Path, len: usize) -> io::Result<Self> {
        Self::leaving(folder, len, room_left())
    }

    fn leaving(folder: &Path, len: usize, room: u64) -> io::Result<Self> {
        if len == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "empty file-backed CPU storage",
            ));
        }
        room_for(folder, len as u64, room)?;
        let file = tempfile::tempfile_in(folder)?;
        file.set_len(len as u64)?;
        // SAFETY: our open, writable file has len zero-initialised bytes.
        // The view remains valid until Drop; the file stays open meanwhile.
        let at = unsafe {
            let section = CreateFileMappingW(
                file.as_raw_handle(),
                std::ptr::null(),
                PAGE_READWRITE,
                0,
                0,
                std::ptr::null(),
            );
            if section.is_null() {
                return Err(io::Error::last_os_error());
            }
            let at = MapViewOfFile(section, FILE_MAP_WRITE, 0, 0, len);
            let error = at.Value.is_null().then(io::Error::last_os_error);
            CloseHandle(section);
            if let Some(error) = error {
                return Err(error);
            }
            at
        };
        Ok(Self { at, _file: file })
    }

    /// The caller must restrict concurrent writes to disjoint ranges and
    /// keep this storage alive while using the returned pointer.
    pub(crate) fn as_mut_ptr(&mut self) -> *mut u8 {
        self.at.Value.cast()
    }
}

impl Drop for MappedStorage {
    fn drop(&mut self) {
        // SAFETY: this is the live view created by new, owned by this value.
        unsafe {
            UnmapViewOfFile(self.at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_snapshots_start_zero_and_keep_each_written_page() {
        let folder = tempfile::tempdir().unwrap();
        let len = 3 * 4096 + 37;
        let mut stored = MappedStorage::new(folder.path(), len).unwrap();
        // SAFETY: the view owns exactly len writable bytes until stored drops.
        let bytes = unsafe { std::slice::from_raw_parts_mut(stored.as_mut_ptr(), len) };
        assert!(bytes.iter().all(|&v| v == 0));
        for (i, byte) in bytes.iter_mut().enumerate() {
            *byte = i.wrapping_mul(71) as u8;
        }
        for (i, byte) in bytes.iter().enumerate() {
            assert_eq!(*byte, i.wrapping_mul(71) as u8);
        }
        drop(stored);
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
    }

    #[test]
    fn empty_snapshots_are_rejected_without_creating_a_file() {
        let folder = tempfile::tempdir().unwrap();
        assert!(MappedStorage::new(folder.path(), 0).is_err());
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
    }

    #[test]
    fn disk_room_guard_respects_four_gib_reserve() {
        assert!(leaves_room(5 << 30, 1 << 30, ROOM_LEFT));
        assert!(!leaves_room(5 << 30, (1 << 30) + 1, ROOM_LEFT));
        assert!(!leaves_room(2 << 30, 3 << 30, 0));
        let folder = tempfile::tempdir().unwrap();
        let err = MappedStorage::leaving(folder.path(), 4096, u64::MAX)
            .err()
            .expect("StorageFull");
        assert_eq!(err.kind(), io::ErrorKind::StorageFull);
    }
}
