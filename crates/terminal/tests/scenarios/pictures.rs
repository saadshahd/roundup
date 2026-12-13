use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use sha2::{Digest, Sha256};

use crate::common::{open, sh, until_exit};

fn fixture() -> Vec<u8> {
    let text: String = include_str!("../fixtures/claude-code-kitty-u1.hex")
        .split_whitespace()
        .collect();
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

async fn played(dir: &tempfile::TempDir) -> (terminal::Terminals, String, String) {
    played_bytes(dir, &fixture()).await
}

async fn played_bytes(
    dir: &tempfile::TempDir,
    bytes: &[u8],
) -> (terminal::Terminals, String, String) {
    let bin = dir.path().join("fixture.bin");
    std::fs::write(&bin, bytes).unwrap();
    let (terminals, _) = open(dir);
    let mut spawned = terminals
        .spawn(sh(dir.path(), &format!("cat '{}'", bin.display())))
        .await
        .unwrap();
    let (printed, _) = until_exit(&mut spawned).await;
    (terminals, spawned.id.clone(), printed)
}

fn pictures_in(printed: &str) -> Vec<&str> {
    printed
        .split("\x1b]7503;")
        .skip(1)
        .map(|rest| rest.split("\x1b\\").next().unwrap())
        .collect()
}

#[tokio::test]
async fn u5984b_a_picture_keeps_the_cells_it_arrived_in() {
    let dir = tempfile::tempdir().unwrap();
    let (terminals, id, _) = played(&dir).await;
    let snapshot = terminals.snapshot(&id).unwrap();
    let mut shown = vt100::Parser::new(snapshot.rows, snapshot.cols, 0);
    shown.process(&STANDARD.decode(snapshot.data).unwrap());
    let mut plain = vt100::Parser::new(24, 80, 0);
    plain.process(&fixture());
    assert_eq!(shown.screen().contents(), plain.screen().contents());
    assert_eq!(shown.screen().contents().matches('\u{10eeee}').count(), 300);
}

#[tokio::test]
async fn u5984c_the_stream_carries_a_path_never_picture_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let (_, _, printed) = played(&dir).await;
    assert!(!printed.contains("\x1b_G"));
    let found = pictures_in(&printed);
    assert_eq!(found.len(), 1);
    assert!(found[0].len() < 512);
    let path = found[0]
        .split(';')
        .find_map(|field| field.strip_prefix("path="))
        .unwrap();
    let png = std::fs::read(path).unwrap();
    let digest: String = Sha256::digest(&png)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert!(path.ends_with(&format!("{digest}.png")));
    assert!(png.starts_with(b"\x89PNG"));
}

#[tokio::test]
async fn u5984d_a_snapshot_lists_the_pictures_the_log_references() {
    let dir = tempfile::tempdir().unwrap();
    let (terminals, id, printed) = played(&dir).await;
    let path = pictures_in(&printed)[0]
        .split(';')
        .find_map(|field| field.strip_prefix("path="))
        .unwrap()
        .to_owned();
    let listed = terminals.snapshot(&id).unwrap().pictures.unwrap();
    assert_eq!(listed.get("7161573"), Some(&path));
    assert!(std::path::Path::new(&path).exists());
    terminals.kill(&id).await.ok();
}

fn path_of(picture: &str) -> std::path::PathBuf {
    picture
        .split(';')
        .find_map(|field| field.strip_prefix("path="))
        .unwrap()
        .into()
}

#[tokio::test]
async fn u5984e_a_codex_pet_frame_replaces_the_last() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = include_bytes!("../fixtures/codex-pets-kitty.bin");
    let (terminals, id, printed) = played_bytes(&dir, bytes).await;
    let frames = pictures_in(&printed);
    let placed: Vec<&str> = frames
        .iter()
        .copied()
        .filter(|f| f.starts_with("picture;"))
        .collect();
    assert_eq!(placed.len(), 3);
    for frame in &placed {
        assert!(frame.len() < 512);
        for key in ["a=T", "c=9", "r=5", "C=1"] {
            assert!(frame.split(';').any(|f| f == key), "{frame} lacks {key}");
        }
    }
    assert!(frames.iter().any(|f| f.starts_with("delete;")));

    let snapshot = terminals.snapshot(&id).unwrap();
    let mut shown = vt100::Parser::new(snapshot.rows, snapshot.cols, 0);
    shown.process(&STANDARD.decode(&snapshot.data).unwrap());
    let mut plain = vt100::Parser::new(snapshot.rows, snapshot.cols, 0);
    plain.process(bytes);
    assert_eq!(
        shown.screen().cursor_position(),
        plain.screen().cursor_position()
    );

    let listed = snapshot.pictures.unwrap();
    assert_eq!(listed.len(), 1);
    let last = path_of(placed[2]);
    assert_eq!(
        listed.get("49374").map(std::path::Path::new),
        Some(last.as_path())
    );
    for old in &placed[..2] {
        let old = path_of(old);
        assert!(old == last || !old.exists(), "{} stays", old.display());
    }
    assert!(last.exists());
    terminals.kill(&id).await.ok();
}
