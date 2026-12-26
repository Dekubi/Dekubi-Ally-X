/// The value of `key`: the last line that names it, trimmed.
pub fn read_value(text: &str, key: &str) -> Option<String> {
    text.lines()
        .filter_map(|l| l.split_once('='))
        .rfind(|(k, _)| k.trim() == key)
        .map(|(_, v)| v.trim().to_owned())
}

/// `text` with each of `updates` written: over the first line of its key (later lines of
/// the same key go), else at the end. Comments and other keys are kept as they are.
pub fn merge(text: &str, updates: &[(&str, String)]) -> String {
    let eol = if text.is_empty() || text.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut done = vec![false; updates.len()];
    let mut out = String::new();
    for line in text.lines() {
        let key = line.split_once('=').map(|(k, _)| k.trim());
        match key.and_then(|k| updates.iter().position(|(n, _)| *n == k)) {
            Some(i) if done[i] => {}
            Some(i) => {
                done[i] = true;
                out.push_str(&format!("{}={}{eol}", updates[i].0, updates[i].1));
            }
            None => {
                out.push_str(line);
                out.push_str(eol);
            }
        }
    }
    for (k, v) in updates
        .iter()
        .enumerate()
        .filter(|(i, _)| !done[*i])
        .map(|(_, u)| u)
    {
        out.push_str(&format!("{k}={v}{eol}"));
    }
    out
}
