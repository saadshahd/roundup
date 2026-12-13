#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

const CREATING: [&str; 8] = [
    "create_dir",
    "fs::write",
    "File::create",
    "fs::rename",
    "symlink",
    "Paths::new",
    "OpenOptions",
    "fs::copy",
];

const LISTED: [&str; 1] = ["claude_code/launch/remote.rs"];

fn sources(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            sources(&path, found);
            continue;
        }
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if name.ends_with(".rs") && !name.contains("tests") {
            found.push(path);
        }
    }
}

fn functions(text: &str) -> Vec<String> {
    let text = text.split("#[cfg(test)]").next().unwrap_or(text);
    let mut parts: Vec<String> = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim_start();
        let starts = [
            "fn ",
            "pub fn ",
            "pub(crate) fn ",
            "pub(super) fn ",
            "async fn ",
        ]
        .iter()
        .any(|prefix| trimmed.starts_with(prefix) || trimmed.starts_with(&format!("pub {prefix}")));
        if starts || parts.is_empty() {
            parts.push(String::new());
        }
        let last = parts.last_mut().unwrap();
        last.push_str(line);
        last.push('\n');
    }
    parts
}

#[test]
fn wl8847c_no_source_writes_under_the_project_folder_but_the_listed_ones() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&src, &mut files);
    let mut writers = Vec::new();
    for file in files {
        let relative = file
            .strip_prefix(&src)
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let text = std::fs::read_to_string(&file).unwrap();
        for body in functions(&text) {
            if body.contains("join(\".roundup\")")
                && CREATING.iter().any(|call| body.contains(call))
            {
                writers.push(relative.clone());
            }
        }
    }
    writers.sort();
    writers.dedup();
    assert_eq!(
        writers, LISTED,
        "a write under the Project's .roundup (WL8847c)"
    );
}
