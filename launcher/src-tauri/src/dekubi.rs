//! Local F5 options. No credentials, server contact or session creation here.
use crate::{Launcher, Reply, begin_operation, reply};
use anyhow::{Context, Result, ensure};
use std::path::{Path, PathBuf};
use tauri::State;

#[path = "../../../apps/larp/src/dekubi/kv.rs"]
mod kv;

const DLL: &str = "DEKUBI_MOD_DLL";

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Options {
    dll: String,
    dll_found: bool,
    nick: String,
    configured: bool,
}

fn home() -> Result<PathBuf> {
    let var = |key: &str| {
        std::env::var_os(key)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    var("DEKUBI_HOME")
        .or_else(|| var("LOCALAPPDATA").map(|p| p.join("DekubiX")))
        .context("Missing Dekubi X settings directory")
}

fn read(path: &Path) -> Result<String> {
    match std::fs::read_to_string(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        r => Ok(r?),
    }
}

fn options(dir: &Path) -> Result<Options> {
    let dll = kv::read_value(&read(&dir.join("dekubi-settings.txt"))?, DLL).unwrap_or_default();
    let online = dir.join("online.cfg");
    let nick = kv::read_value(&read(&online)?, "nick").unwrap_or_default();
    Ok(Options {
        dll_found: valid_dll(Path::new(&dll)),
        dll,
        nick,
        configured: online.is_file(),
    })
}

fn valid_dll(p: &Path) -> bool {
    p.is_absolute() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dll")) && p.is_file()
}

fn save(dir: &Path, key: &str, value: &str) -> Result<Options> {
    ensure!(
        !value.chars().any(char::is_control),
        "Invalid control character"
    );
    let value = value.trim();
    let file = match key {
        DLL => {
            ensure!(
                value.is_empty() || valid_dll(Path::new(value)),
                "Choose an existing DLL"
            );
            "dekubi-settings.txt"
        }
        "nick" => {
            ensure!(value.chars().count() <= 16, "Use up to 16 characters");
            "online.cfg"
        }
        _ => anyhow::bail!("Unknown option"),
    };
    std::fs::create_dir_all(dir)?;
    let path = dir.join(file);
    let text = kv::merge(&read(&path)?, &[(key, value.to_owned())]);
    crate::settings::atomic_write(&path, text.as_bytes())?;
    options(dir)
}

#[tauri::command]
pub(crate) fn dekubi_options() -> Reply<Options> {
    if crate::platform::WRAPPED {
        return Err("Windows only".into());
    }
    reply(home().and_then(|dir| options(&dir)))
}

#[tauri::command]
pub(crate) fn save_dekubi_option(
    state: State<'_, Launcher>,
    key: String,
    value: String,
) -> Reply<Options> {
    if crate::platform::WRAPPED {
        return Err("Windows only".into());
    }
    let _guards = begin_operation(&state, "Another operation is in progress")?;
    if state.runner.busy() {
        return Err("Stop Dekubi X before changing F5 options".into());
    }
    reply(home().and_then(|dir| save(&dir, &key, &value)))
}

#[cfg(windows)]
pub(crate) fn apply(child: &mut std::process::Command) -> Result<()> {
    apply_from(child, &home()?)
}

#[cfg(any(windows, test))]
fn apply_from(child: &mut std::process::Command, dir: &Path) -> Result<()> {
    let dll = kv::read_value(&read(&dir.join("dekubi-settings.txt"))?, DLL).unwrap_or_default();
    // Optional online settings must never prevent offline play.
    let nick = read(&dir.join("online.cfg"))
        .ok()
        .and_then(|s| kv::read_value(&s, "nick"));
    if !dll.is_empty() {
        ensure!(
            valid_dll(Path::new(&dll)),
            "F5 DLL missing. Choose another DLL or clear it in Mods."
        );
        child.env(DLL, dll);
    }
    if let Some(nick) = nick.filter(|n| !n.is_empty()) {
        child.env("DEKUBI_ONLINE_NICK", nick);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_are_local_and_preserve_other_fields() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let config = dir.join("online.cfg");
        std::fs::write(&config, "other=ignored\nnick=A\nnick=B\n").unwrap();
        assert_eq!(save(dir, "nick", "Pilot").unwrap().nick, "Pilot");
        assert_eq!(read(&config).unwrap(), "other=ignored\nnick=Pilot\n");
        assert!(save(dir, "nick", "X\nother=Y").is_err());
        assert!(save(dir, "server", "X").is_err());
        let dll = dir.join("custom.DLL");
        std::fs::write(&dll, []).unwrap();
        assert!(save(dir, DLL, dll.to_str().unwrap()).unwrap().dll_found);
        let mut child = std::process::Command::new("fixture");
        apply_from(&mut child, dir).unwrap();
        let env: std::collections::BTreeMap<_, _> = child.get_envs().collect();
        assert_eq!(env[std::ffi::OsStr::new(DLL)], Some(dll.as_os_str()));
        assert_eq!(
            env[std::ffi::OsStr::new("DEKUBI_ONLINE_NICK")],
            Some(std::ffi::OsStr::new("Pilot"))
        );
        assert!(save(dir, DLL, "").unwrap().dll.is_empty());
        std::fs::write(&config, [0xff, 0xfe]).unwrap();
        assert!(options(dir).is_err());
        apply_from(&mut std::process::Command::new("fixture"), dir).unwrap();
    }
}
