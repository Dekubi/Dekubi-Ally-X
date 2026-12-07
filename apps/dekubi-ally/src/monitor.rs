// Dekubi X, GPL-3.0-or-later. After Dekubi Ally (github.com/Dekubi/Dekubi-Ally,
// Fritchii): src/yuzu/dekubi/perf_overlay.cpp and the run summary, by Dekubi.
//! While a title runs: the run summary (`<logs>/last-summary.txt`, rewritten
//! every 10 s, so it is there however the title ends).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Starts the summary writer for a run of `exe`.
pub fn start(exe: &Path, log_dir: Option<PathBuf>) {
    let exe = exe.to_path_buf();
    let started = SystemTime::now();
    if let Some(dir) = log_dir {
        let summary = dir.join("last-summary.txt");
        let _ = std::thread::Builder::new()
            .name("dekubi-summary".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_secs(10));
                    let _ = std::fs::write(&summary, summary_text(&exe, started));
                }
            });
    }
}

fn summary_text(exe: &Path, started: SystemTime) -> String {
    let secs = started
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let mut out = format!(
        "Dekubi X {}\ngame        : {}\nstarted     : {} (UTC seconds)\ndisplay mode: {}\n",
        env!("CARGO_PKG_VERSION"),
        exe.display(),
        secs,
        std::env::var("DEKUBI_DISPLAY_MODE").unwrap_or_else(|_| "3840x2160".into()),
    );
    match ally_gpu::stats::totals() {
        Some(t) => out.push_str(&format!(
            "in world    : {} frame lines (menus and loading left out)\naverage fps : {:.1}\nlowest fps  : {:.1}\nVRAM peak   : {} MB\n",
            t.seconds, t.average_fps, t.lowest_fps, t.vram_peak_mb
        )),
        None => out.push_str("no frame yet\n"),
    }
    if let Some(s) = ally_gpu::stats::snapshot() {
        out.push_str(&format!(
            "last second : {:.1} fps, {:.1} ms, {} draws, VRAM {} / {} MB\n",
            s.fps, s.ms, s.draws, s.vram_used_mb, s.vram_budget_mb
        ));
    }
    out
}
