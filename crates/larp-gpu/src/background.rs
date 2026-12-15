//! `LARP_D3D12_BACKGROUND` (off by default; `=1` leaves the runtime's
//! background work as it is): switches off D3D12 background shader
//! recompilation ("D3D Background Thread"s) with
//! `ID3D12Device6::SetBackgroundProcessingMode`.
//!
//! Ported from DropItLikeItsHot 1.4 (GPL-3.0-or-later), originally from
//! dsvk/bandaid (GPL-3.0-or-later) after Darner's `DARNER_D3D12_BACKGROUND`.
//!
//! `SetBackgroundProcessingMode` requires Windows Developer Mode; when
//! refused, `crate::bgidle` (`LARP_D3D_BG_IDLE`) lowers those threads to
//! `THREAD_PRIORITY_IDLE` so they stop competing with game threads.

use std::ffi::OsStr;

use windows::Win32::Graphics::Direct3D12::{
    D3D12_BACKGROUND_PROCESSING_MODE_DISABLE_BACKGROUND_WORK, D3D12_MEASUREMENTS_ACTION_KEEP_ALL,
    ID3D12Device, ID3D12Device6,
};
use windows::core::Interface;

/// Where Windows keeps the Developer Mode setting (`HKEY_LOCAL_MACHINE`).
pub const DEV_MODE_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock";
/// The DWORD that is 1 with Developer Mode on.
pub const DEV_MODE_VALUE: &str = "AllowDevelopmentWithoutDevLicense";

/// What the call came to: background work switched off, or why not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Switched off.
    Off,
    /// Left on by `LARP_D3D12_BACKGROUND=1`.
    LeftOn,
    /// The device has no `ID3D12Device6`.
    NoDevice6,
    /// The runtime refused the call (Windows Developer Mode off, as a rule).
    Refused,
}

impl Outcome {
    /// Whether the driver's background threads still run because the call
    /// could not switch them off (not because a switch asked for them).
    pub(crate) fn still_running_unasked(self) -> bool {
        matches!(self, Outcome::NoDevice6 | Outcome::Refused)
    }
}

/// Whether `LARP_D3D12_BACKGROUND` explicitly opts back into background work.
fn background_left_on(value: Option<&OsStr>) -> bool {
    value
        .and_then(|v| v.to_str())
        .map(str::trim)
        .is_some_and(|v| {
            v == "1"
                || v.eq_ignore_ascii_case("on")
                || v.eq_ignore_ascii_case("true")
                || v.eq_ignore_ascii_case("yes")
        })
}

/// Called once the host device is made.
pub(crate) fn at_device(device: &ID3D12Device) {
    let outcome = switch_off(device);
    crate::bgidle::start(outcome.still_running_unasked());
}

fn switch_off(device: &ID3D12Device) -> Outcome {
    if background_left_on(std::env::var_os("LARP_D3D12_BACKGROUND").as_deref()) {
        tracing::info!(
            "the runtime's background shader work is left as it is (LARP_D3D12_BACKGROUND=1)"
        );
        return Outcome::LeftOn;
    }
    let Ok(device6) = device.cast::<ID3D12Device6>() else {
        tracing::warn!(
            "LARP_D3D12_BACKGROUND: the device has no ID3D12Device6; background work left as it is"
        );
        return Outcome::NoDevice6;
    };
    // SAFETY: plain device setting with no event or out-parameter.
    let set = unsafe {
        device6.SetBackgroundProcessingMode(
            D3D12_BACKGROUND_PROCESSING_MODE_DISABLE_BACKGROUND_WORK,
            D3D12_MEASUREMENTS_ACTION_KEEP_ALL,
            None,
            None,
        )
    };
    match set {
        Ok(()) => {
            tracing::info!(
                ok = true,
                "the runtime's background shader work is switched off (LARP_D3D12_BACKGROUND=1 turns it back on)"
            );
            Outcome::Off
        }
        Err(e) => {
            let dev = developer_mode();
            tracing::warn!(
                ok = false,
                error = %e,
                windows_developer_mode = developer_mode_word(dev),
                "{}",
                refused_text(dev)
            );
            Outcome::Refused
        }
    }
}

fn refused_text(dev: Option<bool>) -> &'static str {
    match dev {
        Some(true) => {
            "the runtime's background shader work could NOT be switched off, though Windows Developer Mode is on: \
             the graphics driver keeps compiling shaders on its \"D3D Background\" threads beside the game; \
             LARP_D3D_BG_IDLE lowers those threads to idle priority"
        }
        _ => {
            "the runtime's background shader work could NOT be switched off: SetBackgroundProcessingMode needs Windows \
             Developer Mode (Windows Settings > System > For developers), which is off on this PC; \
             meanwhile LARP_D3D_BG_IDLE lowers those \"D3D Background\" threads to idle priority"
        }
    }
}

fn developer_mode_word(dev: Option<bool>) -> &'static str {
    match dev {
        Some(true) => "on",
        Some(false) => "off",
        None => "unknown",
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Windows Developer Mode as the registry has it: `Some(false)` when missing
/// or 0, `None` when the key could not be read for another reason.
pub fn developer_mode() -> Option<bool> {
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
    let (key, name) = (wide(DEV_MODE_KEY), wide(DEV_MODE_VALUE));
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: NUL-terminated names and a DWORD-sized out value.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut value).cast(),
            &mut size,
        )
    };
    match status {
        ERROR_SUCCESS => Some(value != 0),
        ERROR_FILE_NOT_FOUND => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_refused_or_missing_call_leaves_the_threads_unasked() {
        assert!(Outcome::Refused.still_running_unasked());
        assert!(Outcome::NoDevice6.still_running_unasked());
        assert!(!Outcome::Off.still_running_unasked());
        assert!(!Outcome::LeftOn.still_running_unasked());
    }

    #[test]
    fn background_env_defaults_to_off() {
        assert!(!background_left_on(None));
        assert!(!background_left_on(Some(OsStr::new("0"))));
        assert!(!background_left_on(Some(OsStr::new("off"))));
        assert!(background_left_on(Some(OsStr::new("1"))));
        assert!(background_left_on(Some(OsStr::new(" on "))));
    }

    #[test]
    fn developer_mode_registry_read_answers() {
        assert!(developer_mode().is_some());
    }
}
