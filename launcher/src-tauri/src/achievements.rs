//! Read-only local offline achievement history for the launcher.
//!
//! Reuses the compiled shared Moonshot clean-room catalog in
//! `crates/larp-game/src/achievements.rs` (preserving fingerprint
//! `0x7b18_e794_9580_dcb7`). Reads only bounded local files beside
//! `7952987A/settings.ini`, never creates directories or writes files,
//! never discovers saves, never imports external progress, and never
//! exposes backup or reset workflows.

use std::collections::BTreeMap;
use std::io::Read as _;
use std::path::Path;

use serde::Serialize;

#[allow(dead_code)]
#[path = "../../../crates/larp-game/src/achievements.rs"]
mod catalog;

use catalog::{AchievementTier, BASE_COUNT, Catalog, PLATINUM_ID};

const TITLE_ID: u32 = 0x7952_987A;
const HEADER: &str = "dekubi-offline-progress-v1";
const MAX_PAYLOAD_BYTES: u64 = 64 * 1024;
const MAX_ACHIEVEMENT_ID: u32 = 4096;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AchievementItem {
    pub id: u32,
    pub title: String,
    pub description: String,
    pub percent: u8,
    pub unlocked: bool,
    pub tier: &'static str,
    pub gamerscore: u16,
    pub max_value: u32,
    pub current_value: u32,
    pub masked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AchievementsSnapshot {
    pub has_progress_file: bool,
    pub custom_catalog_loaded: bool,
    pub unlocked: usize,
    pub base_total: usize,
    pub gamerscore: u32,
    pub max_gamerscore: u32,
    pub platinum_unlocked: bool,
    pub items: Vec<AchievementItem>,
}

fn tier_label(tier: AchievementTier) -> &'static str {
    match tier {
        AchievementTier::Bronze => "Bronze",
        AchievementTier::Silver => "Silver",
        AchievementTier::Gold => "Gold",
        AchievementTier::Mythic => "Mythic",
    }
}

/// Reject remote and device paths before any file lookup. Check from the
/// volume root down so a junction cannot redirect a later metadata read.
pub fn local_history_dir(data_dir: &Path) -> bool {
    use std::path::Component;
    if !data_dir.is_absolute() || data_dir.components().any(|c| c == Component::ParentDir) {
        return false;
    }
    #[cfg(windows)]
    {
        use std::path::Prefix;
        use windows::{Win32::Storage::FileSystem::GetDriveTypeW, core::HSTRING};
        let Some(Component::Prefix(prefix)) = data_dir.components().next() else {
            return false;
        };
        let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
            return false;
        };
        let root = HSTRING::from(format!("{}:\\", char::from(letter)));
        // SAFETY: root is a terminated drive root. Allow removable, fixed and RAM disks.
        if !matches!(unsafe { GetDriveTypeW(&root) }, 2 | 3 | 6) {
            return false;
        }
    }
    let settings = crate::settings::path(data_dir);
    let parents: Vec<_> = settings.ancestors().skip(1).collect();
    for dir in parents.into_iter().rev() {
        match std::fs::symlink_metadata(dir) {
            Ok(meta) if meta.is_dir() && !redirected(&meta) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => break,
            _ => return false,
        }
    }
    true
}

#[cfg(windows)]
fn redirected(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    meta.file_attributes() & 0x400 != 0 // FILE_ATTRIBUTE_REPARSE_POINT
}

#[cfg(not(windows))]
fn redirected(meta: &std::fs::Metadata) -> bool {
    meta.is_symlink()
}

fn read_bounded_utf8(path: &Path) -> Option<String> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || redirected(&meta) || meta.len() > MAX_PAYLOAD_BYTES {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    file.take(MAX_PAYLOAD_BYTES + 1)
        .read_to_string(&mut text)
        .ok()?;
    (text.len() as u64 <= MAX_PAYLOAD_BYTES).then_some(text)
}

#[derive(Default)]
struct Progress {
    entries: BTreeMap<u32, u8>,
    completed: Vec<u32>,
}

impl Progress {
    fn decode(text: &str) -> Option<Self> {
        let mut rows = text.trim_start_matches('\u{feff}').lines();
        if rows.next()? != HEADER {
            return None;
        }
        let _seeded: bool = rows.next()?.parse().ok()?;
        let mut state = Self::default();
        for row in rows {
            let (id, pct) = row.split_once('\t')?;
            let id: u32 = id.parse().ok()?;
            let pct: u8 = pct.parse().ok()?;
            if !(1..=MAX_ACHIEVEMENT_ID).contains(&id)
                || pct > 100
                || state.entries.insert(id, pct).is_some()
            {
                return None;
            }
            if pct == 100 {
                state.completed.push(id);
            }
        }
        Some(state)
    }
}

/// Loads a bounded, read-only snapshot of local offline achievements from `data_dir`.
pub fn load_snapshot(data_dir: &Path) -> AchievementsSnapshot {
    let settings_path = crate::settings::path(data_dir);
    let progress_path = settings_path.with_file_name("offline-achievements-v1.tsv");
    let catalog_path = settings_path.with_file_name("achievements-catalog.tsv");

    let mut catalog = Catalog::for_title(TITLE_ID, None);
    let custom_catalog_loaded =
        read_bounded_utf8(&catalog_path).is_some_and(|text| catalog.apply_tsv(&text));

    let (has_progress_file, state) = match read_bounded_utf8(&progress_path)
        .and_then(|text| Progress::decode(&text))
    {
        Some(progress) => (true, progress),
        None => (false, Progress::default()),
    };

    let history = catalog.history(&state.entries, &state.completed);
    let unlocked = history.unlocked;
    let gamerscore = history.gamerscore;
    let max_gamerscore = catalog.total_gamerscore();
    let platinum_unlocked = state.entries.get(&PLATINUM_ID) == Some(&100);
    let mut items = Vec::with_capacity(history.rows.len());
    for row in history.rows {
        let def = row.entry;
        let pct = row.percent;
        let is_unlocked = pct == 100;
        let masked = def.hidden && !is_unlocked;
        let (title, description, score) = if masked {
            (
                "Secret achievement".to_owned(),
                "Details appear when you unlock this achievement.".to_owned(),
                0,
            )
        } else {
            (def.title, def.description, def.gamerscore)
        };
        items.push(AchievementItem {
            id: def.id,
            title,
            description,
            percent: pct,
            unlocked: is_unlocked,
            tier: if masked { "" } else { tier_label(def.tier) },
            gamerscore: score,
            max_value: if masked { 1 } else { def.max_value },
            current_value: if masked { 0 } else { row.current },
            masked,
        });
    }

    AchievementsSnapshot {
        has_progress_file,
        custom_catalog_loaded,
        unlocked,
        base_total: BASE_COUNT as usize,
        gamerscore,
        max_gamerscore,
        platinum_unlocked,
        items,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_moonshot_catalog_fingerprint_and_stays_read_only_when_missing() {
        assert_eq!(
            catalog::builtin_catalog_fingerprint(),
            0x7b18_e794_9580_dcb7
        );
        let temp = tempfile::tempdir().unwrap();
        let missing = temp.path().join("does-not-exist");
        let snap = load_snapshot(&missing);
        assert!(!missing.exists(), "read-only snapshot must not create directories");
        assert!(!snap.has_progress_file);
        assert!(!snap.custom_catalog_loaded);
        assert_eq!(snap.unlocked, 0);
        assert_eq!(snap.base_total, 54);
        assert_eq!(snap.max_gamerscore, 1000);
        assert_eq!(snap.items.len(), 55);
        assert!(snap.items.iter().find(|it| it.id == 1).unwrap().masked);
    }

    #[test]
    fn masks_locked_secrets_applies_custom_catalog_and_caps_extra_ids() {
        let temp = tempfile::tempdir().unwrap();
        let title_dir = temp.path().join("7952987A");
        std::fs::create_dir_all(&title_dir).unwrap();
        std::fs::write(
            title_dir.join("achievements-catalog.tsv"),
            "1\tCustom Story One\tCustom hidden desc\n2\tCustom Story Two\tShown once unlocked\n",
        )
        .unwrap();
        let mut progress = format!("{HEADER}\ntrue\n2\t100\n1\t40\n");
        for id in 100..120 {
            progress.push_str(&format!("{id}\t100\n"));
        }
        std::fs::write(title_dir.join("offline-achievements-v1.tsv"), progress).unwrap();

        let snap = load_snapshot(temp.path());
        assert!(snap.has_progress_file);
        assert!(snap.custom_catalog_loaded);
        assert_eq!(snap.unlocked, 1);
        assert_eq!(snap.gamerscore, 10);
        assert_eq!(snap.items.len(), 64);

        let locked_secret = snap.items.iter().find(|it| it.id == 1).unwrap();
        assert!(locked_secret.masked);
        assert_eq!(locked_secret.title, "Secret achievement");
        assert_eq!(locked_secret.gamerscore, 0);

        let unlocked_secret = snap.items.iter().find(|it| it.id == 2).unwrap();
        assert!(!unlocked_secret.masked);
        assert_eq!(unlocked_secret.title, "Custom Story Two");
        assert_eq!(unlocked_secret.description, "Shown once unlocked");
        assert_eq!(unlocked_secret.gamerscore, 10);
    }

    #[test]
    fn history_only_reads_local_directories() {
        assert!(!local_history_dir(Path::new("relative")));
        let temp = tempfile::tempdir().unwrap();
        assert!(local_history_dir(temp.path()));
        assert!(!local_history_dir(&temp.path().join("..")));
        #[cfg(windows)]
        {
            assert!(!local_history_dir(Path::new(r"\\server\share\history")));
            assert!(!local_history_dir(Path::new(r"\\.\pipe\history")));
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(temp.path(), temp.path().join("7952987A")).unwrap();
            assert!(!local_history_dir(temp.path()));
        }
    }

    #[test]
    fn history_uses_applied_overrides_and_keeps_completion_separate_from_custom_score() {
        let temp = tempfile::tempdir().unwrap();
        let title_dir = temp.path().join("7952987A");
        std::fs::create_dir_all(&title_dir).unwrap();
        let overrides = title_dir.join("achievements-catalog.tsv");
        std::fs::write(&overrides, "# comments only\n0\tinvalid\n").unwrap();
        assert!(!load_snapshot(temp.path()).custom_catalog_loaded);
        std::fs::write(&overrides, "90\tBonus\tCustom\t25\n91\tTarget\tCustom\t5\tgold\tfalse\t9\n92\tHidden\tSecret\t0\tgold\ttrue\t15\n").unwrap();
        std::fs::write(
            title_dir.join("offline-achievements-v1.tsv"),
            format!("{HEADER}\ntrue\n2\t100\n90\t100\n91\t50\n"),
        ).unwrap();
        let snap = load_snapshot(temp.path());
        assert!(snap.custom_catalog_loaded);
        assert_eq!((snap.unlocked, snap.gamerscore, snap.max_gamerscore), (1, 35, 1030));
        let row = |id| snap.items.iter().find(|i| i.id == id).unwrap();
        assert_eq!((row(91).current_value, row(91).max_value), (5, 9));
        assert!(row(92).masked);
        assert_eq!((row(92).tier, row(92).max_value), ("", 1));
        assert_eq!(row(PLATINUM_ID).percent, 1);
        assert_eq!(row(PLATINUM_ID).current_value, 1);
        assert!(!snap.platinum_unlocked);
        assert_eq!(snap.items.len(), 58);
    }

    #[test]
    fn rejects_oversized_or_malformed_progress_files() {
        let temp = tempfile::tempdir().unwrap();
        let title_dir = temp.path().join("7952987A");
        std::fs::create_dir_all(&title_dir).unwrap();
        std::fs::write(
            title_dir.join("offline-achievements-v1.tsv"),
            "not-a-valid-header\ntrue\n1\t100\n",
        )
        .unwrap();
        let snap = load_snapshot(temp.path());
        assert!(!snap.has_progress_file);
        assert_eq!(snap.unlocked, 0);

        let huge = format!("{HEADER}\ntrue\n{}", "1\t10\n".repeat(20_000));
        std::fs::write(title_dir.join("offline-achievements-v1.tsv"), huge).unwrap();
        let snap = load_snapshot(temp.path());
        assert!(!snap.has_progress_file);
    }
}
