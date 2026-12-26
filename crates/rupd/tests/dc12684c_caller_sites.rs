use std::path::Path;

fn sources(dir: &Path, found: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|ext| ext == "rs")
            && !path.to_string_lossy().ends_with("tests.rs")
        {
            found.push((
                path.to_string_lossy().into_owned(),
                std::fs::read_to_string(&path).unwrap(),
            ));
        }
    }
}

#[test]
fn dc12684c_every_call_that_depends_on_the_caller_asks_agent_of_peer() {
    let mut files = Vec::new();
    sources(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    files.sort();
    let asks: Vec<&str> = files
        .iter()
        .filter(|(_, text)| text.contains("agent_of_peer"))
        .map(|(path, _)| path.rsplit("src/").next().unwrap())
        .collect();
    assert_eq!(asks, ["evidence.rs", "route/gates.rs"]);

    let deciding: Vec<&str> = files
        .iter()
        .filter(|(_, text)| text.contains("terminal_writer"))
        .map(|(path, _)| path.rsplit("src/").next().unwrap())
        .collect();
    assert_eq!(
        deciding,
        ["connection.rs", "route/gates.rs", "route/mod.rs"]
    );

    let by_other_way: Vec<&str> = files
        .iter()
        .filter(|(_, text)| text.contains("inherited_environ") || text.contains("inherited_socket"))
        .map(|(path, _)| path.as_str())
        .collect();
    assert!(by_other_way.is_empty(), "{by_other_way:?}");
}
