//! D3DKMT query adapted from Larp More Better 0.9.0 hags.rs (GPL-3.0-or-later).
//! Only diagnose a Streamline refusal. Never infer live state from OS version.

use windows::Win32::Foundation::LUID;
use windows_sys::Wdk::Graphics::Direct3D::{
    D3DKMT_CLOSEADAPTER, D3DKMT_OPENADAPTERFROMLUID, D3DKMT_QUERYADAPTERINFO, D3DKMT_WDDM_2_7_CAPS, D3DKMTCloseAdapter,
    D3DKMTOpenAdapterFromLuid, D3DKMTQueryAdapterInfo, KMTQAITYPE_WDDM_2_7_CAPS,
};

pub(crate) fn advice(adapter: LUID) -> &'static str {
    hint(caps_on(adapter), crate::tdr::dword("HwSchMode"))
}

fn hint(caps: Option<u32>, mode: Option<u32>) -> &'static str {
    match (caps.map(|v| v & 3), mode) {
        (Some(3), _) => "GPU scheduling is active. Check the NVIDIA driver and Streamline versions",
        (Some(1), Some(2)) => "GPU scheduling is set to on but inactive. Restart Windows",
        (Some(1), _) => "Enable hardware-accelerated GPU scheduling and restart Windows",
        (Some(0), _) => "This adapter does not report hardware scheduling support",
        (_, Some(2)) => "GPU scheduling is set to on. Restart Windows if recently changed",
        _ => "Check hardware scheduling for this adapter in Windows graphics settings",
    }
}

fn caps_on(adapter: LUID) -> Option<u32> {
    let mut open = D3DKMT_OPENADAPTERFROMLUID {
        AdapterLuid: windows_sys::Win32::Foundation::LUID { LowPart: adapter.LowPart, HighPart: adapter.HighPart },
        hAdapter: 0,
    };
    // SAFETY: live input and output storage for the synchronous open call.
    if unsafe { D3DKMTOpenAdapterFromLuid(&mut open) } < 0 {
        return None;
    }
    let mut caps = D3DKMT_WDDM_2_7_CAPS::default();
    let mut query = D3DKMT_QUERYADAPTERINFO {
        hAdapter: open.hAdapter,
        Type: KMTQAITYPE_WDDM_2_7_CAPS,
        pPrivateDriverData: (&raw mut caps).cast(),
        PrivateDriverDataSize: size_of::<D3DKMT_WDDM_2_7_CAPS>() as u32,
    };
    // SAFETY: the caps buffer matches its declared size and outlives the query.
    let status = unsafe { D3DKMTQueryAdapterInfo(&mut query) };
    // SAFETY: release our successfully opened handle exactly once.
    unsafe { D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: open.hAdapter }) };
    // SAFETY: only inspect the initialized DWORD on success.
    (status >= 0).then(|| unsafe { caps.Anonymous.Value })
}

#[test]
fn adapter_state_precedes_preferences_and_unknown_stays_unknown() {
    assert!(hint(Some(7), Some(1)).contains("active"));
    assert!(hint(Some(1), Some(2)).contains("inactive"));
    assert!(hint(Some(1), None).contains("Enable"));
    assert!(hint(Some(0), Some(2)).contains("does not report"));
    assert!(hint(None, None).starts_with("Check"));
    assert!(!hint(None, Some(2)).contains("active"));
}
