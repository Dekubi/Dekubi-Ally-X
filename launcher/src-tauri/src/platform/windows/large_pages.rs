//! Windows large pages. Token and LSA routines adapted from Larp More Better
//! 0.9.0, launcher/apps/larp-launcher/src/large_pages.rs (GPL-3.0-or-later).
use anyhow::{Context, Result, ensure};
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_PARAMETER, HANDLE, HLOCAL, LUID, LocalFree},
        Security::{
            Authentication::Identity::{
                LSA_HANDLE, LSA_OBJECT_ATTRIBUTES, LSA_UNICODE_STRING, LsaAddAccountRights, LsaClose,
                LsaNtStatusToWinError, LsaOpenPolicy, POLICY_CREATE_ACCOUNT, POLICY_LOOKUP_NAMES,
            },
            Authorization::ConvertStringSidToSidW,
            GetTokenInformation, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, PSID, SE_LOCK_MEMORY_NAME,
            TOKEN_ELEVATION_TYPE, TOKEN_PRIVILEGES, TOKEN_QUERY, TokenElevationType, TokenElevationTypeLimited,
            TokenPrivileges,
        },
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    },
    core::{HSTRING, PWSTR},
};
use core::ffi::c_void;

const PRIVILEGE_NAME: &str = "SeLockMemoryPrivilege";

/// Read-only status of `SeLockMemoryPrivilege` on the current process token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LargePageStatus {
    /// Current process token holds `SeLockMemoryPrivilege` (present in
    /// `TokenPrivileges`; `larp.exe` / mimalloc can enable it at runtime).
    Available,
    /// Current process is running under a UAC-filtered local Administrator
    /// token (`TokenElevationTypeLimited`), which strips `SeLockMemoryPrivilege`
    /// even after the right is granted and Windows has rebooted.
    FilteredAdminToken,
    /// Current process token does not hold `SeLockMemoryPrivilege`.
    NeedsPrivilege,
    /// Status could not be queried (non-Windows host or Win32 query error).
    Unknown,
}

/// Classify `LargePageStatus` from `TokenPrivileges` presence and whether the
/// process holds a UAC-filtered Administrator token (`TokenElevationTypeLimited`).
pub fn classify_token_status(
    has_lock_memory_priv: bool,
    is_limited_admin_token: bool,
) -> LargePageStatus {
    if has_lock_memory_priv {
        LargePageStatus::Available
    } else if is_limited_admin_token {
        LargePageStatus::FilteredAdminToken
    } else {
        LargePageStatus::NeedsPrivilege
    }
}

/// Encode a Windows privilege name for `LSA_UNICODE_STRING`.
///
/// Returns `(utf16_with_nul, length_bytes, max_length_bytes)` where
/// `length_bytes` excludes the terminating NUL and `max_length_bytes` includes
/// it, matching the Win32 `LSA_UNICODE_STRING` contract.
pub fn encode_lsa_privilege_utf16(name: &str) -> Result<(Vec<u16>, u16, u16)> {
    ensure!(
        !name.is_empty() && !name.contains('\0'),
        "Invalid LSA privilege name"
    );
    let mut wide: Vec<u16> = name.encode_utf16().collect();
    let byte_len = wide
        .len()
        .checked_mul(2)
        .and_then(|n| u16::try_from(n).ok())
        .context("LSA privilege name exceeds u16 byte length")?;
    wide.push(0);
    let max_byte_len = wide
        .len()
        .checked_mul(2)
        .and_then(|n| u16::try_from(n).ok())
        .context("LSA privilege name exceeds u16 maximum byte length")?;
    Ok((wide, byte_len, max_byte_len))
}

struct HandleGuard(HANDLE);
impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

struct LocalMemGuard(*mut c_void);
impl Drop for LocalMemGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = LocalFree(Some(HLOCAL(self.0)));
            }
        }
    }
}

struct LsaPolicyGuard(LSA_HANDLE);
impl Drop for LsaPolicyGuard {
    fn drop(&mut self) {
        if self.0.0 != 0 {
            unsafe {
                let _ = LsaClose(self.0);
            }
        }
    }
}

fn open_current_token() -> Result<HandleGuard> {
    let mut token = HANDLE::default();
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)
            .context("OpenProcessToken failed")?;
    }
    Ok(HandleGuard(token))
}

pub fn detect_status() -> LargePageStatus {
    detect_status_inner().unwrap_or(LargePageStatus::Unknown)
}

fn detect_status_inner() -> Result<LargePageStatus> {
    let token = open_current_token()?;
    let mut target_luid = LUID::default();
    unsafe {
        LookupPrivilegeValueW(None, SE_LOCK_MEMORY_NAME, &mut target_luid)
            .context("LookupPrivilegeValueW(SeLockMemoryPrivilege) failed")?;
    }

    let mut needed = 0u32;
    let probe = unsafe { GetTokenInformation(token.0, TokenPrivileges, None, 0, &mut needed) };
    if probe.is_ok() || needed == 0 {
        return Ok(LargePageStatus::Unknown);
    }
    if let Err(err) = probe
        && err.code() != ERROR_INSUFFICIENT_BUFFER.to_hresult()
    {
        return Err(err.into());
    }

    let words = (needed as usize).div_ceil(size_of::<u64>());
    let mut buf = vec![0u64; words];
    unsafe {
        GetTokenInformation(
            token.0,
            TokenPrivileges,
            Some(buf.as_mut_ptr().cast()),
            needed,
            &mut needed,
        )
        .context("GetTokenInformation(TokenPrivileges) failed")?;
    }

    let header_offset = std::mem::offset_of!(TOKEN_PRIVILEGES, Privileges);
    ensure!(
        (header_offset..=std::mem::size_of_val(&*buf)).contains(&(needed as usize)),
        "Truncated TOKEN_PRIVILEGES buffer"
    );
    // SAFETY: the aligned allocation holds the returned byte count, including PrivilegeCount.
    let count = unsafe { buf.as_ptr().cast::<u32>().read() } as usize;
    let max_entries = (needed as usize - header_offset) / size_of::<LUID_AND_ATTRIBUTES>();
    ensure!(count <= max_entries, "Invalid TOKEN_PRIVILEGES count");

    // SAFETY: the preceding count check bounds the array, including tokens with no entries.
    let entries_ptr = unsafe {
        buf.as_ptr()
            .cast::<u8>()
            .add(header_offset)
            .cast::<LUID_AND_ATTRIBUTES>()
    };
    let entries = unsafe { std::slice::from_raw_parts(entries_ptr, count) };
    let has_priv = entries.iter().any(|entry| {
        entry.Luid.LowPart == target_luid.LowPart && entry.Luid.HighPart == target_luid.HighPart
    });
    if has_priv {
        return Ok(classify_token_status(true, false));
    }

    // Check whether Windows UAC filtered this local Administrator token
    // (TokenElevationTypeLimited strips SeLockMemoryPrivilege even after
    // grant + reboot unless launched elevated).
    let mut elev_type = TOKEN_ELEVATION_TYPE::default();
    let mut elev_len = 0u32;
    let elev_ok = unsafe {
        GetTokenInformation(
            token.0,
            TokenElevationType,
            Some((&mut elev_type as *mut TOKEN_ELEVATION_TYPE).cast()),
            size_of::<TOKEN_ELEVATION_TYPE>() as u32,
            &mut elev_len,
        )
        .is_ok()
    };
    let is_limited = elev_ok
        && (elev_len as usize) >= size_of::<TOKEN_ELEVATION_TYPE>()
        && elev_type == TokenElevationTypeLimited;
    Ok(classify_token_status(false, is_limited))
}

/// Grant `SeLockMemoryPrivilege` directly through Win32 LSA APIs on the
/// validated SID. Zero temp files, zero `secedit`, additive by construction.
pub fn apply_elevated_grant_exit_code(sid: &str) -> u32 {
    if !super::approval::valid_sid(sid) || !(sid.starts_with("S-1-5-21-") || sid.starts_with("S-1-12-1-")) {
        return ERROR_INVALID_PARAMETER.0;
    }
    let sid_h = HSTRING::from(sid);
    let mut psid = PSID::default();
    if let Err(err) = unsafe { ConvertStringSidToSidW(&sid_h, &mut psid) } {
        let code = (err.code().0 as u32) & 0xFFFF;
        return if code != 0 {
            code
        } else {
            ERROR_INVALID_PARAMETER.0
        };
    }
    let _sid_guard = LocalMemGuard(psid.0);

    let attrs = LSA_OBJECT_ATTRIBUTES {
        Length: size_of::<LSA_OBJECT_ATTRIBUTES>() as u32,
        ..Default::default()
    };
    let desired = (POLICY_CREATE_ACCOUNT | POLICY_LOOKUP_NAMES) as u32;
    let mut policy = LSA_HANDLE::default();
    let open_status = unsafe { LsaOpenPolicy(None, &attrs, desired, &mut policy) };
    let open_err = unsafe { LsaNtStatusToWinError(open_status) };
    if open_err != 0 {
        return open_err;
    }
    let policy_guard = LsaPolicyGuard(policy);

    let Ok((mut wide, byte_len, max_byte_len)) = encode_lsa_privilege_utf16(PRIVILEGE_NAME)
    else {
        return ERROR_INVALID_PARAMETER.0;
    };
    let right = LSA_UNICODE_STRING {
        Length: byte_len,
        MaximumLength: max_byte_len,
        Buffer: PWSTR(wide.as_mut_ptr()),
    };
    // SAFETY: the policy, SID and right name remain owned here through the call.
    let add_status = unsafe { LsaAddAccountRights(policy_guard.0, psid, &[right]) };
    unsafe { LsaNtStatusToWinError(add_status) }
}


pub(super) fn check(status: LargePageStatus) -> crate::pcsetup::Check {
    use crate::pcsetup::{Check, Status};
    let info = |detail| Check::new("large-pages", "Large pages", Status::Info, detail);
    match status {
        LargePageStatus::Available => info("Lock pages in memory is available. Enable large pages in Advanced to request them at launch."),
        LargePageStatus::FilteredAdminToken => info("Windows filtered this administrator token. Large pages are unavailable for this launch."),
        LargePageStatus::Unknown => info("Could not check the Lock pages in memory right."),
        LargePageStatus::NeedsPrivilege => info("Optional. Granting Lock pages in memory lets this Windows account pin RAM. Sign out afterward. This does not enable the game option.")
            .fix("Grant Lock pages in memory", true, false),
    }
}

pub(crate) fn configure(child: &mut std::process::Command, requested: bool) {
    const KEY: &str = "MIMALLOC_ALLOW_LARGE_OS_PAGES";
    if std::env::var_os(KEY).is_some() || std::env::var_os("MIMALLOC_LARGE_OS_PAGES").is_some()
        || child.get_envs().any(|(name, _)| name.eq_ignore_ascii_case(KEY))
    {
        return;
    }
    let enabled = std::env::var("LARP_LARGE_PAGES").map_or(requested, |v| matches!(v.trim(), "1" | "auto"));
    if enabled && detect_status() == LargePageStatus::Available {
        child.env(KEY, "1");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_pages_are_opt_in_and_never_imported_from_profiles() {
        let mut local = crate::config::LaunchOptions::default();
        assert!(!local.large_pages);
        local.large_pages = true;
        assert!(!local.portable().large_pages);
        assert!(local.portable().with_local_from(&local).large_pages);
        assert!(!local.with_local_from(&Default::default()).large_pages);
    }

    #[test]
    fn only_a_missing_right_offers_an_explicit_grant() {
        use LargePageStatus::*;
        for status in [Available, FilteredAdminToken, Unknown] {
            assert!(check(status).fix.is_none());
        }
        assert!(check(NeedsPrivilege).admin);
        assert_eq!(classify_token_status(true, true), Available);
        assert_eq!(classify_token_status(false, true), FilteredAdminToken);
        assert_eq!(classify_token_status(false, false), NeedsPrivilege);
        let (wide, len, capacity) = encode_lsa_privilege_utf16(PRIVILEGE_NAME).unwrap();
        assert_eq!(len + 2, capacity);
        assert_eq!(wide.last(), Some(&0));
        assert_eq!(wide.len() * 2, usize::from(capacity));
    }
}
