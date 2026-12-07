// Ported from Dekubi-Ally-X (github.com/Dekubi/Dekubi-Ally-X, GPL-3.0-or-later), based on
// larp/larpcity (GPL-3.0-or-later).
//! The Dekubi X shell around `larp`: the launcher window (a double click on `Dekubi X.exe`),
//! the environment and data folder it hands the title, a notify-only update check, and
//! SCSKiller's pre-launch checks. Everything Dekubi-specific lives here; the rest of the
//! program is larp's own.

#[cfg(windows)]
pub mod launcher;
pub mod play;
pub mod scskiller;
pub mod update;

/// Whether this program was started as `Dekubi X.exe` (the file name decides; `Larp.exe`
/// and `larp.exe` are the same binary and keep larp's own defaults).
pub fn as_dekubi() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|p| {
            p.file_stem()
                .map(|s| play::is_dekubi_name(&s.to_string_lossy()))
        })
        .unwrap_or(false)
}

/// The command line, parsed. Run as `Dekubi X.exe` it names itself that in `--help` and
/// `--version`; `larp.exe` and `Larp.exe` keep larp's own name (SunshineMenu-Larp and the
/// upstream docs go by it).
pub fn parse_cli<C: clap::Parser>() -> C {
    if !as_dekubi() {
        return C::parse();
    }
    let command = C::command()
        .name("Dekubi X")
        .bin_name("Dekubi X")
        .about("Dekubi X — Xbox Series compatibility layer, based on larp");
    C::from_arg_matches(&command.get_matches()).unwrap_or_else(|e| e.exit())
}

/// Dekubi X keeps its data (saves, settings) in `%LOCALAPPDATA%\DekubiX\data` where
/// `LARP_DATA_DIR` does not say otherwise. Nothing is moved or copied. Call first thing in
/// `main`, before any thread reads the environment.
pub fn apply_data_dir_default() {
    let var = |k: &str| std::env::var_os(k);
    let dir = play::data_dir_default(
        as_dekubi(),
        var("LARP_DATA_DIR").as_deref(),
        var("DEKUBI_HOME").as_deref(),
        var("LOCALAPPDATA").as_deref(),
    );
    if let Some(dir) = dir {
        // SAFETY: at the start of `main`, before any thread of ours exists.
        unsafe { std::env::set_var("LARP_DATA_DIR", dir) };
    }
}

/// What `Dekubi X.exe run --execute` does before the title starts: SCSKiller's checks.
pub fn on_execute() {
    if !as_dekubi() {
        return;
    }
    if let Ok(cfg) = larp_core::Config::load() {
        scskiller::run_on_launch(&cfg.cache_dir);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_version_is_a_release_one() {
        let v = env!("CARGO_PKG_VERSION");
        assert_eq!(v, "0.2.1");
        let parts: Vec<&str> = v.split('.').collect();
        assert_eq!(parts.len(), 3, "{v}");
        assert!(parts[2] != "0" || parts[1] != "0", "never N.0.0: {v}");
        assert!(parts[1] != "0" || parts[2] == "0", "never N.0: {v}");
    }
}
