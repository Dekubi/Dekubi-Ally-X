#[path = "../build_support/shader_sources.rs"]
mod shader_sources;

#[test]
fn missing_replacement_sources_are_an_error() {
    let root = std::env::temp_dir().join(format!(
        "larp-build-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system clock after Unix epoch")
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).expect("temporary test directory");
    let missing = root.join("missing-replacement-sources");
    let error = shader_sources::source_files(&missing).unwrap_err();
    let _ = std::fs::remove_dir_all(&root);
    assert!(error.contains("cannot read replacement shader sources"));
    assert!(error.contains(&*missing.to_string_lossy()));
}

#[test]
fn an_error_while_listing_is_an_error() {
    let sources = std::path::Path::new("shaders/replace");
    let entries = vec![
        Ok(sources.join("0123456789abcdef.compute.views")),
        Err(std::io::Error::other("injected read error")),
        Ok(sources.join("fedcba9876543210.pixel.hlsl")),
    ];
    let error = shader_sources::collect_paths(sources, entries.into_iter()).unwrap_err();
    assert!(error.contains("cannot enumerate replacement shader sources"));
    assert!(error.contains("injected read error"));
}

#[test]
fn a_full_listing_keeps_every_path() {
    let sources = std::path::Path::new("shaders/replace");
    let paths = vec![
        sources.join("0123456789abcdef.compute.views"),
        sources.join("fedcba9876543210.pixel.hlsl"),
    ];
    let listed = shader_sources::collect_paths(sources, paths.clone().into_iter().map(Ok)).unwrap();
    assert_eq!(listed, paths);
}

/// The triangle's and the instance's values of a committed hit may only be read where there is
/// one: a read on a miss can hang RDNA 4 cards. Each read must sit in an `if` that says so.
#[test]
fn committed_hit_reads_sit_behind_a_hit_test() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shaders/replace");
    let indent = |l: &str| l.len() - l.trim_start().len();
    let mut reads = 0;
    let mut bare = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if !path.extension().is_some_and(|e| e == "hlsl" || e == "hlsli") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            let getter = line.split(".Committed").skip(1).any(|r| {
                !r.starts_with("Status(") && !r.starts_with("RayT(")
            });
            if !getter || line.trim_start().starts_with("//") {
                continue;
            }
            reads += 1;
            let mut inside = indent(line);
            let guarded = lines[..i].iter().rev().take(80).any(|l| {
                let code = l.trim();
                if code.is_empty() || code == "{" || indent(l) >= inside {
                    return false;
                }
                inside = indent(l);
                code.starts_with("if (")
                    && (code.contains("hit") || code.contains("COMMITTED_TRIANGLE_HIT") || {
                        // Generated shaders can name the hit flag with an SSA number.
                        let flag = code.trim_start_matches("if (").trim_end_matches(')');
                        let query = line.split(".Committed").next().unwrap().split_whitespace().last().unwrap();
                        let assignment = format!("{flag} = {query}.CommittedStatus() == COMMITTED_TRIANGLE_HIT;");
                        lines[..i].iter().rev().take(80)
                            .find(|prev| prev.trim().starts_with(&format!("{flag} = ")))
                            .is_some_and(|prev| prev.trim() == assignment)
                    })
            });
            if !guarded {
                bare.push(format!("{}:{}", path.display(), i + 1));
            }
        }
    }
    assert!(reads > 1000, "only {reads} reads found");
    assert!(bare.is_empty(), "reads without a hit test: {bare:#?}");
}
