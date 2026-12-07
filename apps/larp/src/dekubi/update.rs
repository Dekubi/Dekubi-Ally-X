// Ported from Dekubi-Ally-X (github.com/Dekubi/Dekubi-Ally-X, GPL-3.0-or-later), based on
// larp/larpcity (GPL-3.0-or-later).
//! Update check for the launcher: the newest release of `Dekubi/Dekubi-Ally-X` on
//! GitHub (pre-releases included) against this build's version. Notify only:
//! nothing is downloaded or replaced. One request to api.github.com a launch,
//! with a generic User-Agent; off with `DEKUBI_UPDATE_CHECK=0` or
//! `update_check=0` in the launcher's settings file.

#[cfg(windows)]
const RELEASES: &str = "https://api.github.com/repos/Dekubi/Dekubi-Ally-X/releases?per_page=1";

/// Whether the check is wanted: not `0` in `DEKUBI_UPDATE_CHECK` or in the
/// settings file's `update_check` (`setting`).
#[cfg(windows)]
pub fn asked(setting: Option<&str>) -> bool {
    let off = |v: &str| v.trim() == "0";
    !std::env::var("DEKUBI_UPDATE_CHECK").is_ok_and(|v| off(&v)) && !setting.is_some_and(off)
}

/// The newest release's tag and page, if it is newer than this build. `None` on
/// any failure (offline, rate limit, no `curl.exe`): the launcher says nothing.
#[cfg(windows)]
pub fn newer() -> Option<(String, String)> {
    use std::os::windows::process::CommandExt;
    let mut curl = std::process::Command::new("curl.exe");
    curl.args([
        "-fsSL",
        "--max-time",
        "5",
        "-H",
        "Accept: application/vnd.github+json",
        "-A",
        "Dekubi-X-update-check",
        RELEASES,
    ]);
    // CREATE_NO_WINDOW: the launcher has no console to share.
    curl.creation_flags(0x0800_0000);
    let out = curl.output().ok().filter(|o| o.status.success())?;
    let tag = tag_name(&String::from_utf8_lossy(&out.stdout))?;
    is_newer(&tag, env!("CARGO_PKG_VERSION")).then(|| {
        let page = format!("https://github.com/Dekubi/Dekubi-Ally-X/releases/tag/{tag}");
        (tag, page)
    })
}

/// Whether release tag `tag` is newer than `current`: by the numbers, and a final release
/// beats a pre-release of the same numbers (`0.2.1` over `0.2.1-rc1`).
pub fn is_newer(tag: &str, current: &str) -> bool {
    matches!((version(tag), version(current)), (Some(t), Some(c)) if t > c)
}

/// The first `"tag_name": "..."` of the answer, if it is a plain tag (it ends up
/// in a URL handed to the shell).
pub fn tag_name(json: &str) -> Option<String> {
    let rest = &json[json.find("\"tag_name\"")? + "\"tag_name\"".len()..];
    let rest = rest
        .trim_start()
        .strip_prefix(':')?
        .trim_start()
        .strip_prefix('"')?;
    let tag = &rest[..rest.find('"')?];
    let plain = !tag.is_empty()
        && tag.len() <= 64
        && tag
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b));
    plain.then(|| tag.to_owned())
}

/// `v0.1.45`, `0.1.45-rc1` -> (`[0, 1, 45]`, final?): the numbers before any suffix, and
/// whether there was no pre-release suffix (so a final release orders after its candidates).
fn version(text: &str) -> Option<([u64; 3], bool)> {
    let text = text.trim().trim_start_matches(['v', 'V']);
    let core = text.split(['-', '+']).next()?;
    let is_final = !text.contains('-');
    let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
    let v = [
        parts.next()??,
        parts.next()??,
        parts.next().unwrap_or(Some(0))?,
    ];
    Some((v, is_final))
}

#[cfg(test)]
mod tests {
    use super::{is_newer, tag_name, version};

    #[test]
    fn versions_compare_by_number() {
        assert_eq!(version("v0.1.45"), Some(([0, 1, 45], true)));
        assert_eq!(version("0.1.45-rc1"), Some(([0, 1, 45], false)));
        assert_eq!(version("0.2"), Some(([0, 2, 0], true)));
        assert!(version("v0.1.100") > version("0.1.99"));
        assert_eq!(version("nightly"), None);
    }

    #[test]
    fn newer_handles_releases_and_pre_releases() {
        assert!(is_newer("v0.2.2", "0.2.1"));
        assert!(
            is_newer("v0.3.0-rc1", "0.2.1"),
            "a newer pre-release is announced"
        );
        assert!(
            is_newer("v0.2.1", "0.2.1-rc1"),
            "the final beats its candidate"
        );
        assert!(
            !is_newer("v0.2.1-rc1", "0.2.1"),
            "a candidate of what is installed is not news"
        );
        assert!(!is_newer("v0.2.1", "0.2.1"));
        assert!(!is_newer("v0.2.0", "0.2.1"));
        assert!(!is_newer("nightly", "0.2.1"));
    }

    #[test]
    fn tag_name_is_read_and_checked() {
        let json = r#"[{"url":"x","tag_name" : "v0.1.45-test","name":"y"}]"#;
        assert_eq!(tag_name(json).as_deref(), Some("v0.1.45-test"));
        assert_eq!(tag_name(r#"{"tag_name":"v1&calc"}"#), None);
        assert_eq!(tag_name(r#"{"message":"rate limited"}"#), None);
    }
}
