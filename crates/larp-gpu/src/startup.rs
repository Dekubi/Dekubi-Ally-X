//! Restart-only INI choices. Preserve the native parsers and never mutate the process environment.

use std::sync::RwLock;

type Choice = (&'static str, &'static str);
static SAVED: RwLock<Vec<Choice>> = RwLock::new(Vec::new());

/// Publish only choices explicitly saved in the title settings file.
pub fn configure(choices: impl Iterator<Item = Choice>) {
    let saved = choices.collect();
    *SAVED.write().unwrap_or_else(|e| e.into_inner()) = saved;
}

fn resolve(env: Result<String, std::env::VarError>, key: &str, saved: &[Choice]) -> Result<String, std::env::VarError> {
    match env {
        Err(std::env::VarError::NotPresent) => saved
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| (*value).to_owned())
            .ok_or(std::env::VarError::NotPresent),
        other => other,
    }
}

pub fn var(key: &str) -> Result<String, std::env::VarError> {
    resolve(std::env::var(key), key, &SAVED.read().unwrap_or_else(|e| e.into_inner()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env::VarError::NotPresent;

    #[test]
    fn explicit_environment_wins_and_unset_stays_unset() {
        let saved = &[("LARP_JOB_FUTEX", "1")];
        assert_eq!(resolve(Ok("0".into()), "LARP_JOB_FUTEX", saved).unwrap(), "0");
        assert_eq!(resolve(Err(NotPresent), "LARP_JOB_FUTEX", saved).unwrap(), "1");
        assert_eq!(resolve(Err(NotPresent), "LARP_HDR_AUTO", saved), Err(NotPresent));
    }
}
