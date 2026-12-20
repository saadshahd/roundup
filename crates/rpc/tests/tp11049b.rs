#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};

const ALLOWED: &[&str] = &[
    "crates/rupd/tests/support/isolate.rs",
    "crates/terminal/tests/support/herdr_core.rs",
];

fn sources(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            found.push(path);
        }
    }
}

fn forwards(line: &str) -> bool {
    let squeezed: String = line.split_whitespace().collect();
    let sets = ["env(\"HC_SESSION\",", "env(\"HOME\","]
        .iter()
        .any(|set| squeezed.contains(set));
    let reads = squeezed.contains("env::var(") || squeezed.contains("env::var_os(");
    let names = ["var(\"HC_SESSION\")", "var_os(\"HC_SESSION\")"]
        .iter()
        .any(|read| squeezed.contains(read));
    (sets && reads) || names
}

#[test]
fn tp11049b_tests_do_not_forward_the_callers_session_or_home() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for krate in std::fs::read_dir(root.join("crates")).unwrap().flatten() {
        let tests = krate.path().join("tests");
        if tests.is_dir() {
            sources(&tests, &mut files);
        }
    }
    let mut bad = Vec::new();
    for file in files {
        let relative = file
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let relative = relative.trim_start_matches("./").to_owned();
        if ALLOWED.contains(&relative.as_str()) {
            continue;
        }
        let text = std::fs::read_to_string(&file).unwrap();
        for (number, line) in text.lines().enumerate().filter(|(_, line)| forwards(line)) {
            bad.push(format!("{relative}:{}: {}", number + 1, line.trim()));
        }
    }
    assert!(
        bad.is_empty(),
        "forwarded the caller's session or HOME:\n{}",
        bad.join("\n")
    );
}
