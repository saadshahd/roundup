use std::collections::BTreeMap;
use std::path::Path;

use agents::worktree::Git;
use contracts::project::ProjectMap;
use serde_json::Value;

use crate::common::Fixture;

fn git(project: &Path, args: &[&str]) {
    let status = std::process::Command::new("git")
        .current_dir(project)
        .args(args)
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

fn write(project: &Path, path: &str, text: impl AsRef<[u8]>) {
    let path = project.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn project() -> Fixture {
    Fixture::in_git_project(":", Git::from_env())
}

async fn map(f: &Fixture) -> ProjectMap {
    let value = f.call("project.map", Value::Null).await.unwrap();
    serde_json::from_value(value).unwrap()
}

fn lines(map: &ProjectMap) -> BTreeMap<&str, u64> {
    map.files
        .iter()
        .map(|file| (file.path.as_str(), file.lines))
        .collect()
}

fn describe(map: &ProjectMap) -> BTreeMap<&str, &str> {
    map.directories
        .iter()
        .filter_map(|folder| Some((folder.path.as_str(), folder.description.as_deref()?)))
        .collect()
}

#[tokio::test]
async fn pm1a_the_map_lists_tracked_files_with_working_tree_lines() {
    let f = project();
    let dir = f.dir.path();
    write(dir, "text.txt", "one\ntwo\nthree\n");
    write(dir, "empty.txt", "");
    write(dir, "binary.bin", b"\0\x01\x02\nmore\n");
    write(dir, "gone.txt", "bye\n");
    write(dir, ".gitignore", "target/\n.roundup/\nfake-claude\n");
    write(dir, "target/out.txt", "built\n");
    std::os::unix::fs::symlink("text.txt", dir.join("link")).unwrap();
    std::fs::create_dir(dir.join("sub")).unwrap();
    git(dir, &["add", "-A"]);
    git(
        dir,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            "160000,1111111111111111111111111111111111111111,sub",
        ],
    );
    git(dir, &["commit", "-q", "-m", "files"]);
    write(dir, "text.txt", "one\ntwo\nthree\nfour\n");
    std::fs::remove_file(dir.join("gone.txt")).unwrap();
    write(dir, "untracked.txt", "x\n");

    let first = map(&f).await;
    let tracked = [
        (".gitignore", 3),
        ("README.md", 1),
        ("binary.bin", 0),
        ("empty.txt", 0),
        ("link", 0),
        ("sub", 0),
        ("text.txt", 4),
    ];
    assert_eq!(lines(&first), BTreeMap::from(tracked));

    write(dir, "text.txt", "one\ntwo\n");
    assert_eq!(
        lines(&map(&f).await)["text.txt"],
        2,
        "each call reads again"
    );
}

#[tokio::test]
async fn pm1b_a_folder_takes_the_first_source_that_exists_cut_to_a_sentence() {
    let f = project();
    let dir = f.dir.path();
    write(dir, "all/README.md", "# All\n\nFrom the readme. More.\n");
    write(dir, "all/mod.rs", "//! From mod.\n");
    write(dir, "all/package.json", r#"{"description":"From package"}"#);
    write(dir, "rs/lib.rs", "//!\n//! From lib. Then more\n");
    write(dir, "rs/package.json", r#"{"description":"From package"}"#);
    write(dir, "beside/inner.txt", "x\n");
    write(dir, "beside.rs", "//! From beside\n");
    write(
        dir,
        "cargo/Cargo.toml",
        "[package]\nname = \"c\"\ndescription = \"From cargo\"\n",
    );
    write(
        dir,
        "node/package.json",
        r#"{"description":"From package"}"#,
    );
    write(dir, "node/index.ts", "// From index\n");
    write(
        dir,
        "line/index.ts",
        "// From the line comment\n// second\n",
    );
    write(dir, "block/index.ts", "/**\n * From the block\n */\n");
    write(dir, "none/file.txt", "x\n");
    write(dir, ".gitignore", ".roundup/\nfake-claude\n");
    git(dir, &["add", "-A"]);

    let map = map(&f).await;
    assert_eq!(
        describe(&map),
        BTreeMap::from([
            ("", "hi"),
            ("all", "From the readme"),
            ("beside", "From beside"),
            ("block", "From the block"),
            ("cargo", "From cargo"),
            ("line", "From the line comment"),
            ("node", "From package"),
            ("rs", "From lib"),
        ])
    );
    assert!(map.directories.iter().any(|folder| folder.path == "none"));
}

#[tokio::test]
async fn pm1b_a_readme_skips_headings_front_matter_html_images_and_links() {
    let f = project();
    let dir = f.dir.path();
    let readme = "---\ntitle: x\n---\n\n# Title\n\n<img src=\"a.png\">\n\n<!--\nhidden\n-->\n\n![logo](a.png)\n\
        [![ci](a.svg)](b) [docs](c)\nhttps://example.com\nThe first prose line. Not this.\n";
    write(dir, "README.md", readme);
    git(dir, &["add", "README.md"]);
    assert_eq!(
        describe(&map(&f).await).get(""),
        Some(&"The first prose line")
    );
}

#[tokio::test]
async fn pm1b_an_owner_line_is_skipped() {
    let f = project();
    let dir = f.dir.path();
    write(dir, "README.md", "Owner: someone\nReal text\n");
    write(dir, "src/lib.rs", "//! owner: x\n//! Real lib\n");
    write(dir, "src/README.md", "Owner: x\n");
    git(dir, &["add", "README.md", "src"]);
    let map = map(&f).await;
    let described = describe(&map);
    assert_eq!(described.get(""), Some(&"Real text"));
    assert_eq!(described.get("src"), Some(&"Real lib"));
}

#[tokio::test]
async fn pm1c_a_folder_without_git_fails_and_says_so() {
    let f = project();
    std::fs::remove_dir_all(f.dir.path().join(".git")).unwrap();
    let err = f.call("project.map", Value::Null).await.unwrap_err();
    assert!(err.message.contains("not a git repository"), "{err:?}");
}
