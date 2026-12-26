// Ported from Dekubi-Ally-X (github.com/Dekubi/Dekubi-Ally-X, GPL-3.0-or-later), based on
// larp/larpcity (GPL-3.0-or-later).
//! Update check for the launcher: the newest release of `Dekubi/Dekubi-Ally-X` on
//! GitHub (pre-releases included) against this build's version. One request to
//! api.github.com a launch, with a generic User-Agent; off with
//! `DEKUBI_UPDATE_CHECK=0` or `update_check=0` in the launcher's settings file.
//!
//! Updating happens only when the player clicks "Update now" ([`prepare`], then
//! [`apply`] in a copy of this exe): the release's zip and `SHA256SUMS.txt` come
//! from this repository's release over HTTPS, the zip's size and SHA-256 must match
//! before anything is unpacked, no entry may leave the zip's top folder, and the old
//! folder is renamed aside (`<install>.old-<version>`) and put back if the swap fails.
//! Files the zip does not carry (logs, `online.cfg`, the DLSS files) are copied over.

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

/// Where a release's files are downloaded from: this repository only.
#[cfg(windows)]
const DOWNLOADS: &str = "https://github.com/Dekubi/Dekubi-Ally-X/releases/download";
/// The name of the copy of this exe that does the swap (from the temp folder, as the
/// install folder cannot be renamed while one of its programs runs).
#[cfg(windows)]
const HELPER: &str = "dekubi-x-update-helper.exe";
/// Set for the launcher the helper starts, so that start keeps the old folder.
#[cfg(windows)]
const JUST_UPDATED: &str = "DEKUBI_JUST_UPDATED";
/// Written into the install folder once a swap has fully finished; only then may the old
/// folder be deleted (a half-finished swap keeps it: the user's files may be only there).
#[cfg(windows)]
const SWAP_OK: &str = ".dekubi-update-ok";

/// `v0.2.5` -> `0.2.5`.
pub fn version_of(tag: &str) -> &str {
    tag.trim_start_matches(['v', 'V'])
}

/// An IPC-supplied tag becomes part of both a URL and a directory name.
pub fn portable_tag(tag: &str) -> bool {
    tag.len() <= 64
        && tag.bytes().all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
        && !tag.contains("..")
        && !tag.ends_with('.')
        && version(tag).is_some()
}

#[test]
fn portable_tag_is_a_single_component() {
    assert!(portable_tag("v0.2.21"));
    for bad in ["v0.2.21/evil", "v0.2.21-..", "v0.2.21-:x", "v0.2.21-\\x"] {
        assert!(!portable_tag(bad));
    }
}

/// The portable zip the release of `tag` carries (`package.ps1`'s name).
pub fn zip_name(tag: &str) -> String {
    format!("Dekubi-Larp-{}-portable.zip", version_of(tag))
}

/// The SHA-256 (lowercase hex) and size `SHA256SUMS.txt` gives `name`; its lines are
/// `<sha256> <bytes> <file>` (`package.ps1`).
pub fn expected(sums: &str, name: &str) -> Option<(String, u64)> {
    sums.lines().find_map(|line| {
        let mut f = line.split_whitespace();
        let (hash, size, file) = (f.next()?, f.next()?, f.next()?);
        let ok = file == name
            && f.next().is_none()
            && hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit());
        ok.then(|| Some((hash.to_ascii_lowercase(), size.parse().ok()?)))?
    })
}

/// Whether zip entry `name` stays inside the top folder `top` (zip-slip): no absolute
/// path, drive, `.` or `..`.
pub fn entry_ok(name: &str, top: &str) -> bool {
    let name = name.replace('\\', "/");
    let mut parts = name.split('/');
    // Windows drops a trailing dot or space (`.. ` would act as `..`).
    parts.next() == Some(top)
        && !name.contains(':')
        && parts.all(|p| p.is_empty() || !(p.ends_with('.') || p.ends_with(' ')))
}

/// The SHA-256 of `data` in lowercase hex (Windows CNG).
#[cfg(windows)]
pub fn sha256_hex(data: &[u8]) -> Option<String> {
    use windows_sys::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
    let mut out = [0u8; 32];
    // SAFETY: a pseudo-handle that needs no opening; the buffers outlive the call.
    let status = unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            std::ptr::null(),
            0,
            data.as_ptr(),
            u32::try_from(data.len()).ok()?,
            out.as_mut_ptr(),
            32,
        )
    };
    (status == 0).then(|| out.iter().map(|b| format!("{b:02x}")).collect())
}

/// `System32\<name>`: never a same-named program beside this exe or on the `PATH`.
#[cfg(windows)]
fn system32(name: &str) -> std::path::PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    std::path::Path::new(&root).join("System32").join(name)
}

/// Downloads `url` (HTTPS only, redirects too) to `to`, at most `max` bytes.
#[cfg(windows)]
fn fetch(url: &str, to: &std::path::Path, max: u64) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let ok = std::process::Command::new(system32("curl.exe"))
        .args([
            "-fsSL",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-time",
            "900",
        ])
        .args([
            "--max-filesize",
            &max.to_string(),
            "-A",
            "Dekubi-X-update",
            "-o",
        ])
        .arg(to)
        .arg(url)
        .creation_flags(0x0800_0000)
        .status()
        .is_ok_and(|s| s.success());
    ok.then_some(())
        .ok_or_else(|| format!("download failed: {url}"))
}

/// Runs `System32\tar.exe <args> <zip>` (in `dir` when given), its output.
#[cfg(windows)]
fn tar(
    args: &[&str],
    zip: &std::path::Path,
    dir: Option<&std::path::Path>,
) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    let mut cmd = std::process::Command::new(system32("tar.exe"));
    cmd.args(args).arg(zip).creation_flags(0x0800_0000);
    if let Some(dir) = dir {
        cmd.arg("-C").arg(dir);
    }
    let out = cmd.output().map_err(|e| format!("tar: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "unpacking failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// `<install>.<suffix>`, beside the install folder (same drive, so renames work).
#[cfg(windows)]
fn sibling(install: &std::path::Path, suffix: &str) -> Result<std::path::PathBuf, String> {
    let name = install.file_name().ok_or("no install folder name")?;
    Ok(install.with_file_name(format!("{}.{suffix}", name.to_string_lossy())))
}

/// The folder this exe updates: only a portable `Dekubi X.exe` (not a build tree's `larp.exe`).
#[cfg(windows)]
pub fn install_dir() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let named = exe
        .file_name()?
        .to_string_lossy()
        .eq_ignore_ascii_case("Dekubi X.exe");
    named.then(|| exe.parent().map(std::path::Path::to_path_buf))?
}

/// Downloads release `tag`, checks it against its `SHA256SUMS.txt` and unpacks it beside
/// `install`; the unpacked folder. Nothing in `install` is touched. `say` reports progress.
#[cfg(windows)]
pub fn prepare(
    tag: &str,
    install: &std::path::Path,
    say: &dyn Fn(String),
) -> Result<std::path::PathBuf, String> {
    if !portable_tag(tag) {
        return Err("Invalid portable release tag".into());
    }
    let ver = version_of(tag);
    let zip = zip_name(tag);
    let tmp = std::env::temp_dir().join(format!("dekubi-x-update-{ver}"));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    say("Update: downloading the checksums...".into());
    let sums_file = tmp.join("SHA256SUMS.txt");
    fetch(
        &format!("{DOWNLOADS}/{tag}/SHA256SUMS.txt"),
        &sums_file,
        64 * 1024,
    )?;
    let sums = std::fs::read_to_string(&sums_file).map_err(|e| e.to_string())?;
    let (hash, size) =
        expected(&sums, &zip).ok_or("SHA256SUMS.txt does not list the zip: refused")?;
    say(format!("Update: downloading {zip} ({} MB)...", size >> 20));
    let zip_file = tmp.join(&zip);
    fetch(&format!("{DOWNLOADS}/{tag}/{zip}"), &zip_file, size)?;
    say("Update: checking SHA-256...".into());
    let data = std::fs::read(&zip_file).map_err(|e| e.to_string())?;
    if data.len() as u64 != size || sha256_hex(&data).as_deref() != Some(hash.as_str()) {
        return Err("the download does not match SHA256SUMS.txt: refused".into());
    }
    drop(data);
    let top = format!("Dekubi X {ver}");
    let entries = tar(&["-tf"], &zip_file, None)?;
    if let Some(bad) = entries.lines().find(|n| !entry_ok(n, &top)) {
        return Err(format!(
            "the zip has a path outside its folder ({bad}): refused"
        ));
    }
    say("Update: unpacking...".into());
    let stage = sibling(install, &format!("update-{ver}"))?;
    let _ = std::fs::remove_dir_all(&stage);
    std::fs::create_dir_all(&stage).map_err(|e| e.to_string())?;
    tar(&["-xf"], &zip_file, Some(&stage))?;
    let staged = stage.join(&top);
    if !staged.join("Dekubi X.exe").is_file() {
        return Err("the zip has no Dekubi X.exe: refused".into());
    }
    Ok(staged)
}

/// Starts a copy of this exe from the temp folder to swap `staged` in for `install`
/// once this process has exited (the caller exits next).
#[cfg(windows)]
pub fn start_helper(install: &std::path::Path, staged: &std::path::Path) -> Result<(), String> {
    // A fresh folder of its own: the helper's folder is searched first for its DLLs.
    let dir = std::env::temp_dir().join(format!("dekubi-x-update-helper-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir(&dir).map_err(|e| format!("making the updater's folder: {e}"))?;
    let helper = dir.join(HELPER);
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    std::fs::copy(exe, &helper).map_err(|e| format!("copying the updater: {e}"))?;
    std::process::Command::new(&helper)
        .current_dir(&dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .arg("apply-update")
        .arg(install)
        .arg(staged)
        .spawn()
        .map(drop)
        .map_err(|e| format!("starting the updater: {e}"))
}

#[cfg(windows)]
fn wait_for_launcher() -> Result<(), String> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, WAIT_OBJECT_0},
        System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
    };
    let Ok(pid) = std::env::var("DEKUBI_UPDATING_PID") else {
        return Ok(());
    };
    let pid: u32 = pid.parse().map_err(|_| "Invalid launcher process ID")?;
    // SAFETY: synchronization only. This process owns and closes the returned handle.
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if process.is_null() {
            let e = std::io::Error::last_os_error();
            return if e.raw_os_error() == Some(ERROR_INVALID_PARAMETER as i32) {
                Ok(()) // Already exited.
            } else {
                Err(e.to_string())
            };
        }
        let result = WaitForSingleObject(process, 30_000);
        CloseHandle(process);
        if result != WAIT_OBJECT_0 {
            return Err("Launcher did not exit. No files changed.".into());
        }
    }
    Ok(())
}

/// The helper's work (`apply-update`): renames `install` aside, moves `staged` in, copies
/// the user files over and starts the new launcher; on any failure the old folder goes back.
#[cfg(windows)]
pub fn apply(install: &std::path::Path, staged: &std::path::Path) -> Result<(), String> {
    wait_for_launcher()?;
    let old = sibling(install, &format!("old-{}", env!("CARGO_PKG_VERSION")))?;
    let _ = std::fs::remove_dir_all(&old);
    // The launcher is exiting; its files stay locked a moment, a running game's longer.
    let mut tries = 0;
    while let Err(e) = std::fs::rename(install, &old) {
        tries += 1;
        if tries == 60 {
            return Err(format!(
                "{} is in use (close Dekubi X and the game): {e}",
                install.display()
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    let swap = std::fs::rename(staged, install)
        .and_then(|()| keep_user_files(&old, install))
        .map_err(|e| e.to_string());
    if let Err(e) = swap {
        if install.exists()
            && let Err(r) = std::fs::rename(install, staged)
        {
            return Err(format!(
                "{e}; moving the new version out failed ({r}): your old files are in {}",
                old.display()
            ));
        }
        return match std::fs::rename(&old, install) {
            Ok(()) => Err(format!("{e} (nothing changed: the old version is back)")),
            Err(r) => Err(format!(
                "{e}; putting the old version back failed ({r}): it is in {}",
                old.display()
            )),
        };
    }
    std::fs::write(install.join(SWAP_OK), b"").map_err(|e| e.to_string())?;
    std::process::Command::new(install.join("Dekubi X.exe"))
        .current_dir(install)
        .env_remove("DEKUBI_UPDATING_PID")
        .env(JUST_UPDATED, "1")
        .spawn()
        .map(drop)
        .map_err(|e| format!("updated, but starting it failed: {e}"))
}

/// [`apply`] for `main`, its error shown in a message box (the helper has no window).
#[cfg(windows)]
pub fn apply_and_report(install: &std::path::Path, staged: &std::path::Path) -> anyhow::Result<()> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
    if let Err(e) = apply(install, staged) {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (body, caption) = (
            wide(&format!("The update was not applied: {e}")),
            wide("Dekubi X update"),
        );
        // SAFETY: NUL-terminated strings that outlive the call.
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                body.as_ptr(),
                caption.as_ptr(),
                MB_ICONERROR,
            )
        };
        anyhow::bail!(e);
    }
    Ok(())
}

/// Copies every file under `from` that `to` lacks: the user's files (logs, `online.cfg`,
/// the DLSS files fetched later). What the new zip brings wins.
pub fn keep_user_files(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let dest = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            std::fs::create_dir_all(&dest)?;
            keep_user_files(&entry.path(), &dest)?;
        } else if !dest.exists() {
            std::fs::copy(entry.path(), &dest)?;
        }
    }
    Ok(())
}

/// At a launcher start after the one the update made: the previous version's folder and
/// the update's leftovers (staging folder, temp downloads, helper) go.
#[cfg(windows)]
pub fn clean_after_update(install: &std::path::Path) {
    if std::env::var_os(JUST_UPDATED).is_some() {
        return;
    }
    let remove = |p: &std::path::Path| {
        let _ = if p.is_dir() {
            std::fs::remove_dir_all(p)
        } else {
            std::fs::remove_file(p)
        };
    };
    let swapped = install.join(SWAP_OK);
    let old_ok = swapped.exists();
    if let (Some(parent), Some(name)) = (install.parent(), install.file_name()) {
        let prefix = format!("{}.", name.to_string_lossy());
        for e in std::fs::read_dir(parent).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n.strip_prefix(&prefix)
                .is_some_and(|r| (old_ok && r.starts_with("old-")) || r.starts_with("update-"))
            {
                remove(&e.path());
            }
        }
    }
    let _ = std::fs::remove_file(swapped);
    for e in std::fs::read_dir(std::env::temp_dir())
        .into_iter()
        .flatten()
        .flatten()
    {
        if e.file_name()
            .to_string_lossy()
            .starts_with("dekubi-x-update-")
        {
            remove(&e.path());
        }
    }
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
    use super::{entry_ok, expected, is_newer, keep_user_files, tag_name, version, zip_name};

    #[test]
    fn sums_are_read_and_checked() {
        let h = "AB".repeat(32);
        let sums = format!("{h} 1234 Dekubi-Larp-0.2.5-portable.zip\n");
        assert_eq!(zip_name("v0.2.5"), "Dekubi-Larp-0.2.5-portable.zip");
        assert_eq!(
            expected(&sums, &zip_name("V0.2.5")),
            Some(("ab".repeat(32), 1234))
        );
        assert_eq!(expected(&sums, "other.zip"), None);
        assert_eq!(
            expected(&format!("{} 1 a.zip", "g".repeat(64)), "a.zip"),
            None,
            "not hex"
        );
        assert_eq!(expected("abc 1 a.zip", "a.zip"), None, "too short");
        assert_eq!(expected(&format!("{h} x a.zip"), "a.zip"), None, "no size");
    }

    #[test]
    fn zip_slip_is_refused() {
        let top = "Dekubi X 0.2.5";
        assert!(entry_ok("Dekubi X 0.2.5/", top));
        assert!(entry_ok("Dekubi X 0.2.5/D3D12/D3D12Core.dll", top));
        assert!(entry_ok("Dekubi X 0.2.5\\xess\\libxell.dll", top));
        assert!(!entry_ok("Dekubi X 0.2.5/../evil.exe", top));
        assert!(!entry_ok("Dekubi X 0.2.5\\..\\evil.exe", top));
        assert!(!entry_ok("/Windows/evil.exe", top));
        assert!(!entry_ok("C:/evil.exe", top));
        assert!(!entry_ok("Dekubi X 0.2.5/C:evil", top));
        assert!(!entry_ok("Other/evil.exe", top));
        assert!(
            !entry_ok("Dekubi X 0.2.5/.. /evil.exe", top),
            "trailing space"
        );
        assert!(
            !entry_ok("Dekubi X 0.2.5/.../evil.exe", top),
            "trailing dot"
        );
        assert!(!entry_ok("Dekubi X 0.2.5/./x", top));
    }

    #[test]
    fn user_files_are_kept_and_the_new_ones_win() {
        let root = std::env::temp_dir().join(format!("dekubi-keep-test-{}", std::process::id()));
        let (old, new) = (root.join("old"), root.join("new"));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(old.join("SunshineMenu-Larp/data")).unwrap();
        std::fs::create_dir_all(new.join("SunshineMenu-Larp")).unwrap();
        std::fs::write(old.join("SunshineMenu-Larp/data/online.cfg"), "mine").unwrap();
        std::fs::write(old.join("WHATS_NEW.md"), "old").unwrap();
        std::fs::write(new.join("WHATS_NEW.md"), "new").unwrap();
        keep_user_files(&old, &new).unwrap();
        let read = |p: &str| std::fs::read_to_string(new.join(p)).unwrap();
        assert_eq!(read("SunshineMenu-Larp/data/online.cfg"), "mine");
        assert_eq!(read("WHATS_NEW.md"), "new");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn sha256_matches_the_standard_vector() {
        assert_eq!(
            super::sha256_hex(b"abc").as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
    }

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
