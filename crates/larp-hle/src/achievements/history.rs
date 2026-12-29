//! The worker publishes an immutable local view after saving. The menu never
//! waits on storage and never reads request data.
use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}};

use larp_game::achievements::{BASE_COUNT, Catalog, CatalogEntry};

use super::Progress;

static CURRENT: Mutex<Option<Arc<History>>> = Mutex::new(None);
static EXTERNAL: AtomicBool = AtomicBool::new(false);

#[derive(Debug)]
pub(crate) struct Entry {
    pub id: u32,
    pub name: String,
    pub description: String,
    pub percent: u8,
    pub units: Option<(u32, u32)>,
    pub award: Option<String>,
}

impl Entry {
    fn new(item: CatalogEntry, percent: u8, current: u32) -> Self {
        let secret = item.hidden && percent < 100;
        let (name, description) = if secret {
            ("Secret achievement".into(), "Details appear when you unlock this achievement.".into())
        } else {
            (item.title, item.description)
        };
        Self {
            id: item.id, name, description, percent,
            units: (!secret && item.max_value > 1).then_some((current, item.max_value)),
            award: (!secret).then(|| format!("{:?} · {} G", item.tier, item.gamerscore)),
        }
    }
}

#[derive(Debug)]
pub(crate) struct History {
    pub summary: String,
    pub rows: Vec<Entry>,
}

impl History {
    fn build(state: &Progress, catalog: &Catalog) -> Self {
        let snapshot = catalog.history(&state.entries, &state.completed);
        let summary = format!("{}/{BASE_COUNT} unlocked · {} G", snapshot.unlocked, snapshot.gamerscore);
        let rows = snapshot.rows.into_iter()
            .map(|row| Entry::new(row.entry, row.percent, row.current))
            .collect();
        Self { summary, rows }
    }

    pub(crate) fn get(&self, id: u32) -> Option<&Entry> {
        self.rows.iter().find(|row| row.id == id)
    }
}

pub(super) fn publish(state: &Progress, catalog: &Catalog) {
    let history = Arc::new(History::build(state, catalog));
    *CURRENT.lock().unwrap_or_else(|e| e.into_inner()) = Some(history);
}

pub(crate) fn current() -> Option<Arc<History>> {
    CURRENT.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn external(name: &str) -> bool {
    // Names from Larp More Better. Only the existing loader success event
    // counts. Never scan for, load or disable third-party modules here.
    ["achievements.dll", "achievements-with-graphics.dll", "local_achievements.dll",
        "vicetrack.dll", "meritline.dll", "rage9_ach_notifier.dll"].iter().any(|item| name.eq_ignore_ascii_case(item))
}

pub fn loaded(path: &std::path::Path) {
    if path.file_name().and_then(|n| n.to_str()).is_some_and(external) {
        EXTERNAL.store(true, Ordering::Release);
    }
}

pub(super) fn external_notices() -> bool {
    EXTERNAL.load(Ordering::Acquire)
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::COMPLETION;
    use std::time::Duration;

    #[test]
    fn labels_stay_hidden_until_unlocked_and_completion_order_survives_reload() {
        let mut catalog = Catalog::builtin_primary();
        catalog.apply_tsv("1\tMy label\tMy description\n2\tBad\u{202e}name\n");
        assert_eq!(catalog.get(2).unwrap().title, "Fresh Out of Parole");
        let mut state = Progress::default();
        state.apply(vec![(1, 25), (5, 100)], Duration::ZERO);
        let history = History::build(&state, &catalog);
        let secret = history.get(1).unwrap();
        assert_eq!(secret.name, "Secret achievement");
        assert_eq!(secret.award, None);
        assert_eq!(secret.units, None);
        assert_eq!(history.get(COMPLETION).unwrap().units, Some((1, BASE_COUNT)));
        assert_eq!(history.get(COMPLETION).unwrap().percent, 1);
        assert!(!secret.description.contains("My description"));
        state.apply(vec![(1, 100), (5, 100)], Duration::from_secs(70));
        let loaded = Progress::decode(&state.encode()).unwrap();
        let latest = History::build(&loaded, &catalog);
        assert_eq!(latest.rows[0].name, "My label");
        assert_eq!(latest.rows[0].description, "My description");
        assert_eq!(latest.rows[1].id, 5);
        assert_eq!(latest.rows.len(), 55);
    }

    #[test]
    fn unknown_ids_never_displace_the_catalog_or_award_completion() {
        let mut state = Progress::default();
        state.apply((100..200).map(|id| (id, 100)).collect(), Duration::ZERO);
        let history = History::build(&state, &Catalog::builtin_primary());
        assert_eq!(history.rows.len(), 64);
        assert_eq!(history.get(COMPLETION).unwrap().percent, 0);
        assert!(external("Achievements.DLL"));
        assert!(external("Rage9_Ach_Notifier.DLL"));
        assert!(!external("rage9_ach_notifier.dll.old"));
        assert!(!external("other-achievements.dll"));
    }
}
