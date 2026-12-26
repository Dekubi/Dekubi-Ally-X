//! The paired Dekubi X core verifies and stages the selected portable release.
use std::{cmp::Ordering,fs::File,io::Read,path::Path,time::Duration};
use anyhow::{Context,Result,anyhow,ensure};
use serde::{Serialize,Deserialize};
use tauri::AppHandle;
/// Read the release stamp without executing the configured runtime.
pub(crate) fn installed_build_id(path: &Path) -> Option<String> {
    let file = File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_RELEASE_MEMBER {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_RELEASE_MEMBER + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 != meta.len() {
        return None;
    }
    let stamp = build_stamp(&bytes).ok()?;
    Some(std::str::from_utf8(stamp).ok()?.trim_end_matches(';').to_owned())
}

fn build_stamp(exe: &[u8]) -> Result<&[u8]> {
    ensure!(exe.starts_with(b"MZ"), "Not a Dekubi X executable");
    let mut stamp = None;
    for (offset, _) in exe.iter().enumerate().filter(|(_, b)| **b == b'D') {
        let Some(id) = exe[offset..]
            .strip_prefix(b"DEKUBI-BUILD-ID:")
            .and_then(|tail| tail.get(..28))
        else {
            continue;
        };
        if id[..12].iter().all(u8::is_ascii_hexdigit)
            && id[12] == b'-'
            && id[13..27].iter().all(u8::is_ascii_digit)
            && id[27] == b';'
        {
            ensure!(
                stamp.is_none_or(|prev| prev == id),
                "Conflicting Dekubi X build IDs"
            );
            stamp = Some(id);
        }
    }
    stamp.context("Missing Dekubi X build ID")
}
const RELEASE_API: &str = "https://api.github.com/repos/Dekubi/Dekubi-Ally-X/releases";
const RELEASE_PAGE: &str = "https://github.com/Dekubi/Dekubi-Ally-X/releases";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const MAX_RELEASE_MEMBER: u64 = 128 * 1024 * 1024;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_name: String,
    pub release_url: String,
    pub notes: String,
    pub asset_url: Option<String>,
    pub asset_size: Option<u64>,
    pub checksums_url: Option<String>,
    /// Release metadata host, independent of the ZIP delivery endpoint.
    pub source: String,
}

#[cfg(any(windows, test))]
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgress {
    pub stage: String,
    pub message: String,
    pub bytes: u64,
    pub total: Option<u64>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
struct SemVer {
    major: u64,
    minor: u64,
    patch: u64,
    pre: String,
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => compare_prerelease(&self.pre, &other.pre),
            })
    }
}

/// Orders two non-empty pre-release strings by SemVer 2.0.0 rule 11.4:
/// dot-separated identifiers are compared left to right, numeric identifiers
/// compare by value (so `beta.2 < beta.10`), numeric identifiers sort below
/// alphanumeric ones, alphanumeric identifiers compare in ASCII order, and
/// when one list is a prefix of the other the shorter list sorts first
/// (`alpha < alpha.1`).
fn compare_prerelease(a: &str, b: &str) -> Ordering {
    let mut left = a.split('.');
    let mut right = b.split('.');
    loop {
        match (left.next(), right.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => {
                let ord = compare_identifier(x, y);
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

fn compare_identifier(a: &str, b: &str) -> Ordering {
    let numeric = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    match (numeric(a), numeric(b)) {
        (true, true) => {
            // Compare by value without parsing, so arbitrarily long numbers
            // cannot overflow. Leading zeros are not valid SemVer, but if a
            // tag has them they are ignored for the value and only break ties,
            // which keeps `Ord` consistent with the derived `Eq`.
            let x = a.trim_start_matches('0');
            let y = b.trim_start_matches('0');
            x.len()
                .cmp(&y.len())
                .then_with(|| x.cmp(y))
                .then_with(|| a.cmp(b))
        }
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        (false, false) => a.cmp(b),
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn parse_semver(raw: &str) -> Option<SemVer> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    // Build metadata (`+...`) carries no precedence in SemVer, so drop it.
    let stripped = stripped.split_once('+').map_or(stripped, |(v, _)| v);
    let (core, pre) = match stripped.split_once('-') {
        Some((c, p)) => (c, p.to_owned()),
        None => (stripped, String::new()),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(SemVer {
        major,
        minor,
        patch,
        pre,
    })
}

pub(crate) fn compare_versions(current: &str, latest: &str) -> Option<Ordering> {
    Some(parse_semver(current)?.cmp(&parse_semver(latest)?))
}
// Claim either shutdown or the file transaction under one lock. A separate
// "busy" flag checked only by CloseRequested would race a finishing download.
// The UI thread never waits while the installer is modifying/restoring files.
#[derive(Default)]
struct CloseGate(std::sync::Mutex<bool>);

impl CloseGate {
    fn busy(&self) -> bool {
        matches!(self.0.try_lock(), Err(std::sync::TryLockError::WouldBlock))
    }

    fn begin_close(&self) -> bool {
        match self.0.try_lock() {
            Ok(mut closing) => {
                *closing = true;
                true
            }
            Err(std::sync::TryLockError::WouldBlock) => false,
            Err(std::sync::TryLockError::Poisoned(_)) => true,
        }
    }

    fn begin_install(&self) -> Result<std::sync::MutexGuard<'_, bool>> {
        let closing = self.0.try_lock().map_err(|_| anyhow!("Another update is in progress"))?;
        ensure!(!*closing, "Dekubi X is closing");
        Ok(closing)
    }
}

static CLOSE_GATE: CloseGate = CloseGate(std::sync::Mutex::new(false));

pub(crate) fn begin_file_transaction() -> Result<std::sync::MutexGuard<'static, bool>> {
    CLOSE_GATE.begin_install()
}

pub fn busy() -> bool {
    CLOSE_GATE.busy()
}

pub fn begin_close() -> bool {
    CLOSE_GATE.begin_close()
}

#[derive(Deserialize)]
struct Asset {
    name: String,
}
#[derive(Deserialize)]
struct Release {
    assets: Vec<Asset>,
    tag_name: String,
    name: Option<String>,
    body: Option<String>,
    draft: bool,
}
impl Release {
    fn portable(&self) -> bool {
        let Some(v) = self.tag_name.strip_prefix('v') else {
            return false;
        };
        let zip = format!("Dekubi-Larp-{v}-portable.zip");
        !self.draft
            && v.starts_with(|c: char| c.is_ascii_digit())
            && !v.contains("..")
            && !v.ends_with('.')
            && self.tag_name.len() <= 64
            && v.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".-".contains(&c))
            && compare_versions(v, "0.2.20").is_some_and(|order| !order.is_lt())
            && self.assets.iter().any(|a| a.name == "SHA256SUMS.txt")
            && self.assets.iter().any(|a| a.name == zip)
    }
}

#[test]
fn portable_releases_require_a_paired_launcher_and_checksums() {
    let mut release = Release {
        tag_name: "v0.2.20".into(),
        name: None,
        body: None,
        draft: false,
        assets: vec![Asset {
            name: "Dekubi-Larp-0.2.20-portable.zip".into(),
        }],
    };
    assert!(!release.portable());
    release.assets.push(Asset {
        name: "SHA256SUMS.txt".into(),
    });
    assert!(release.portable());
    release.draft = true;
    assert!(!release.portable());
    release.draft = false;
    for tag in ["v0.2.19", "v0.2.21-../x", "v0.2.22"] {
        release.tag_name = tag.into();
        assert!(!release.portable());
    }
}

pub fn previous_releases() -> Result<Vec<UpdateInfo>> {
    let client = reqwest::blocking::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(12))
        .user_agent("Dekubi-X-Launcher")
        .build()?;
    let mut bytes = Vec::new();
    client
        .get(RELEASE_API)
        .send()?
        .error_for_status()?
        .take(2 * 1024 * 1024)
        .read_to_end(&mut bytes)?;
    let releases: Vec<Release> = serde_json::from_slice(&bytes)?;
    Ok(releases
        .into_iter()
        .filter(Release::portable)
        .map(|r| UpdateInfo {
            current_version: CURRENT_VERSION.into(),
            latest_version: r.tag_name[1..].to_owned(),
            update_available: compare_versions(CURRENT_VERSION, &r.tag_name)
                == Some(Ordering::Less),
            release_url: format!("{RELEASE_PAGE}/tag/{}", r.tag_name),
            release_name: r.name.unwrap_or(r.tag_name),
            notes: r.body.unwrap_or_default(),
            asset_url: None,
            asset_size: None,
            checksums_url: None,
            source: "GitHub".into(),
        })
        .collect())
}
pub fn check() -> Result<UpdateInfo> {
    previous_releases()?
        .into_iter()
        .next()
        .context("No published Dekubi X release")
}
#[cfg(not(windows))]
pub fn install_and_restart(
    _: &AppHandle,
    _: &Path,
    _: &Path,
    _: Option<&str>,
) -> Result<UpdateInfo> {
    anyhow::bail!("Install the Linux archive manually")
}

#[cfg(windows)]
pub fn install_and_restart(
    app: &AppHandle,
    _: &Path,
    core: &Path,
    version: Option<&str>,
) -> Result<UpdateInfo> {
    use tauri::Emitter;
    let _gate = begin_file_transaction()?;
    let paired = std::env::current_exe()?.with_file_name("Dekubi X.exe");
    ensure!(
        core.canonicalize()? == paired.canonicalize()?
            && installed_build_id(&paired).as_deref() == Some(env!("DEKUBI_BUILD_ID")),
        "Select the matching Dekubi X.exe beside this launcher before updating"
    );
    let requested = version.context("Choose a published release")?;
    let release = previous_releases()?
        .into_iter()
        .find(|r| Some(r.latest_version.as_str()) == requested.strip_prefix('v'))
        .context("Portable release no longer available")?;
    let _ = app.emit(
        "update-progress",
        UpdateProgress {
            stage: "downloading".into(),
            message: format!("Downloading and verifying {}…", release.latest_version),
            bytes: 0,
            total: None,
        },
    );
    // Wait for the staging process only. The swap helper must outlive us,
    // so never wait for EOF on a pipe it could inherit.
    let mut errors = tempfile::tempfile()?;
    let status = crate::platform::command(&paired)
        .args(["install-portable", requested])
        .env("DEKUBI_UPDATING_PID", std::process::id().to_string())
        .stdout(std::process::Stdio::null())
        .stderr(errors.try_clone()?)
        .status()?;
    if !status.success() {
        use std::io::Seek;
        errors.rewind()?;
        let mut detail = String::new();
        errors.take(4096).read_to_string(&mut detail)?;
        anyhow::bail!("Portable update failed ({status}): {}", detail.trim());
    }
    drop(_gate);
    app.exit(0);
    Ok(release)
}
