//! Bounded arena adapted from Larp More Better 0.9.0 (GPL-3.0-or-later),
//! apps/larp/src/lib.rs and crates/larp-core/src/large_pages.rs. Only for Play.
//! By main(), mimalloc has consumed its environment in a CRT callback. Register
//! a single pinned region instead of changing the allocator-wide option.

use std::ffi::c_void;
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_SUCCESS, GetLastError},
    Security::{
        AdjustTokenPrivileges, LookupPrivilegeValueW, SE_LOCK_MEMORY_NAME, SE_PRIVILEGE_ENABLED,
        TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
    },
    System::{
        Memory::{GetLargePageMinimum, MEM_COMMIT, MEM_LARGE_PAGES, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree},
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::{GetCurrentProcess, OpenProcessToken},
    },
};

const ARENA: usize = 256 << 20;
const MIN_COMMIT: u64 = (4 << 30) + ARENA as u64;

unsafe extern "C" {
    // libmimalloc-sys 0.1.49, v3/include/mimalloc.h.
    fn mi_manage_os_memory(start: *mut c_void, size: usize, committed: bool, pinned: bool, zero: bool, numa: i32) -> bool;
}

fn requested(value: Option<&str>, allocator_override: bool) -> bool {
    !allocator_override && matches!(value.map(str::trim), Some("1" | "auto"))
}

fn roomy(total: u64, available: u64, commit: u64, page: usize) -> bool {
    total >= 23 << 30 && available >= MIN_COMMIT && commit >= MIN_COMMIT && page == 2 << 20
}

pub(super) fn configure() {
    let override_set = ["MIMALLOC_ALLOW_LARGE_OS_PAGES", "MIMALLOC_LARGE_OS_PAGES"]
        .iter()
        .any(|key| std::env::var_os(key).is_some());
    if !requested(std::env::var("LARP_LARGE_PAGES").ok().as_deref(), override_set) {
        return;
    }
    let mut memory = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: an initialized output buffer of the documented size and a plain query.
    let ready = unsafe {
        GlobalMemoryStatusEx(&mut memory) != 0
            && roomy(memory.ullTotalPhys, memory.ullAvailPhys, memory.ullAvailPageFile, GetLargePageMinimum())
    };
    if !ready {
        tracing::info!("large pages: insufficient memory headroom or unsupported page size");
        return;
    }
    let region = match allocate() {
        Ok(region) => region,
        Err(code) => {
            tracing::info!(code, "large pages: normal allocator retained");
            return;
        }
    };
    // SAFETY: a new zero-filled, 2 MiB-aligned, committed and pinned region.
    // Success transfers lifetime to mimalloc. No other code accesses it.
    if unsafe { mi_manage_os_memory(region, ARENA, true, true, true, -1) } {
        tracing::info!(bytes = ARENA, "large pages: registered mimalloc arena");
    } else {
        // SAFETY: this single arena was refused, so it is still exclusively ours.
        unsafe { VirtualFree(region, 0, MEM_RELEASE) };
        tracing::warn!("large pages: mimalloc refused arena");
    }
}

fn allocate() -> Result<*mut c_void, u32> {
    let mut right = TOKEN_PRIVILEGES { PrivilegeCount: 1, ..Default::default() };
    right.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
    let mut previous = TOKEN_PRIVILEGES::default();
    let mut len = 0;
    let mut token = null_mut();
    // SAFETY: request only an existing privilege on our own process token,
    // preserving its previous state. Each buffer has space for the one right.
    unsafe {
        if LookupPrivilegeValueW(null(), SE_LOCK_MEMORY_NAME, &mut right.Privileges[0].Luid) == 0
            || OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token) == 0
        {
            return Err(GetLastError());
        }
        let adjusted = AdjustTokenPrivileges(token, 0, &right, size_of_val(&previous) as u32, &mut previous, &mut len);
        let code = GetLastError();
        let result = if adjusted == 0 || code != ERROR_SUCCESS {
            Err(code)
        } else {
            let region = VirtualAlloc(null(), ARENA, MEM_RESERVE | MEM_COMMIT | MEM_LARGE_PAGES, PAGE_READWRITE);
            if region.is_null() { Err(GetLastError()) } else { Ok(region) }
        };
        if adjusted != 0 && previous.PrivilegeCount != 0
            && (AdjustTokenPrivileges(token, 0, &previous, 0, null_mut(), null_mut()) == 0 || GetLastError() != ERROR_SUCCESS)
        {
            tracing::warn!(code = GetLastError(), "large pages: could not restore process token privilege");
        }
        CloseHandle(token);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opt_in_respects_allocator_overrides() {
        for value in [None, Some(""), Some("0"), Some("bad")] {
            assert!(!requested(value, false));
        }
        for value in ["1", " auto "] {
            assert!(requested(Some(value), false));
            assert!(!requested(Some(value), true));
        }
    }

    #[test]
    fn pressure_or_unsupported_granularity_prevents_locking_ram() {
        let page = 2 << 20;
        assert!(roomy(23 << 30, MIN_COMMIT, MIN_COMMIT, page));
        assert!(!roomy(16 << 30, MIN_COMMIT, MIN_COMMIT, page));
        assert!(!roomy(32 << 30, MIN_COMMIT - 1, MIN_COMMIT, page));
        assert!(!roomy(32 << 30, MIN_COMMIT, MIN_COMMIT - 1, page));
        assert!(!roomy(32 << 30, MIN_COMMIT, MIN_COMMIT, 0));
    }
}
