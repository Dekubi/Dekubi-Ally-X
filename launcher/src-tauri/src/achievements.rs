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
const MAX_EXTRA_IDS: usize = 9;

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

fn read_bounded_utf8(path: &Path) -> Option<String> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_PAYLOAD_BYTES {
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

    let custom_catalog_loaded = read_bounded_utf8(&catalog_path).is_some();
    let catalog = Catalog::for_title(TITLE_ID, Some(&catalog_path));

    let (has_progress_file, state) = match read_bounded_utf8(&progress_path)
        .and_then(|text| Progress::decode(&text))
    {
        Some(progress) => (true, progress),
        None => (false, Progress::default()),
    };

    let percent = |id: u32| state.entries.get(&id).copied().unwrap_or(0);
    let unlocked = (1..=BASE_COUNT).filter(|&id| percent(id) == 100).count();
    let gamerscore: u32 = catalog
        .iter()
        .filter(|e| e.id <= BASE_COUNT && percent(e.id) == 100)
        .map(|e| u32::from(e.gamerscore))
        .sum();
    let max_gamerscore = catalog.total_gamerscore();
    let platinum_unlocked = percent(PLATINUM_ID) == 100;

    let mut items = Vec::with_capacity(64);
    let mut extras = 0usize;
    let ids = state
        .completed
        .iter()
        .rev()
        .copied()
        .chain(
            (1..=BASE_COUNT)
                .chain([PLATINUM_ID])
                .filter(|&id| percent(id) != 100),
        )
        .chain(state.entries.iter().filter_map(|(&id, &pct)| {
            (id > BASE_COUNT && id != PLATINUM_ID && pct != 100).then_some(id)
        }));

    for id in ids {
        if id > BASE_COUNT && id != PLATINUM_ID {
            if extras >= MAX_EXTRA_IDS {
                continue;
            }
            extras += 1;
        }
        let def = catalog.resolve(id);
        let pct = percent(id);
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
            tier: tier_label(def.tier),
            gamerscore: score,
            max_value: def.max_value,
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
