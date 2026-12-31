use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

const CRATES: [&str; 4] = ["rupd", "agents", "messages", "terminal"];
const NEEDLES: [&str; 4] = ["interval(", "interval_at(", "sleep(", "sleep_until("];

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

fn calls(line: &str, needle: &str) -> bool {
    line.match_indices(needle)
        .any(|(at, _)| !line[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_'))
}

fn has_timer(path: &Path) -> bool {
    let name = path.file_name().unwrap().to_string_lossy();
    if path.components().any(|part| {
        let part = part.as_os_str().to_string_lossy();
        part == "tests" || part.ends_with("_tests")
    }) || name.ends_with("tests.rs")
        || name.ends_with("_tests.rs")
        || name.starts_with("test_")
    {
        return false;
    }
    let text = fs::read_to_string(path).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let end = (0..lines.len())
        .find(|&i| {
            lines[i].trim() == "#[cfg(test)]"
                && lines.get(i + 1).is_some_and(|next| {
                    next.trim_start().starts_with("mod ") && next.trim_end().ends_with('{')
                })
        })
        .unwrap_or(lines.len());
    lines[..end]
        .iter()
        .filter(|line| !line.trim_start().starts_with("//"))
        .any(|line| NEEDLES.iter().any(|needle| calls(line, needle)))
}

#[test]
fn ic8900e_every_timer_loop_is_listed() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut hits = BTreeSet::new();
    for krate in CRATES {
        let mut files = Vec::new();
        sources(&root.join("crates").join(krate).join("src"), &mut files);
        hits.extend(files.iter().filter(|path| has_timer(path)).map(|path| {
            path.strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .into_owned()
        }));
    }
    let listed: BTreeSet<String> = fs::read_to_string(root.join("docs/timers.md"))
        .expect("docs/timers.md lists the timer loops")
        .lines()
        .filter_map(|row| {
            let cells: Vec<&str> = row.split('|').map(str::trim).collect();
            let file = cells.get(1)?.trim_matches('`');
            file.starts_with("crates/").then(|| {
                assert!(
                    cells.get(2).is_some_and(|c| !c.is_empty())
                        && cells.get(3).is_some_and(|c| !c.is_empty()),
                    "{file} names no period or wake"
                );
                file.to_owned()
            })
        })
        .collect();
    let unlisted: Vec<_> = hits.difference(&listed).collect();
    let stale: Vec<_> = listed.difference(&hits).collect();
    assert!(unlisted.is_empty(), "timer loops with no row: {unlisted:?}");
    assert!(stale.is_empty(), "rows with no timer loop: {stale:?}");
}
