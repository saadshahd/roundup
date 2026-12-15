//! W3: the ghostty-vt screen engine keeps more of the stream than vt100.
//!
//! The parity legs hold under both engines; the fidelity legs pin what only
//! libghostty-vt delivers and document the vt100 behavior they replace.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use crate::common::{open, sh, until_exit, until_printed};

/// A reattach hands the client a snapshot of the screen and then the raw
/// stream from the cut: feeding both into a fresh Terminal models that.
fn restore_into(dir: &tempfile::TempDir, cols: u16, rows: u16, data: &[u8]) -> String {
    let (terminals, _) = open(dir);
    let id = terminals.open_read_only("w3", cols, rows).unwrap();
    terminals.append(&id, data).unwrap();
    id
}

#[tokio::test]
async fn w3_a_wider_screen_rejoins_the_rows_vt100_left_wrapped() {
    let dir = tempfile::tempdir().unwrap();
    let (terminals, _) = open(&dir);
    let mut params = sh(
        dir.path(),
        "printf '0123456789abcdefghijklmno'; sleep 30",
    );
    (params.cols, params.rows) = (20, 24);
    let mut spawned = terminals.spawn(params).await.unwrap();
    until_printed(&mut spawned.output, "klmno").await;
    terminals.resize(&spawned.id, 40, 24).await.unwrap();
    let screen = terminals.read_screen(&spawned.id, None).unwrap();
    #[cfg(feature = "ghostty-vt")]
    {
        // Reflow: the wrapped tail rejoins its row, nothing is lost.
        assert_eq!(screen.lines, ["0123456789abcdefghijklmno"]);
    }
    #[cfg(not(feature = "ghostty-vt"))]
    {
        // vt100 keeps the wrapped rows as they were: the wave replaces this.
        assert_eq!(screen.lines, ["0123456789abcdefghij", "klmno"]);
    }
    terminals.kill(&spawned.id).await.ok();
}

#[tokio::test]
async fn w3_a_zwj_emoji_cluster_survives_the_snapshot_restore() {
    let dir = tempfile::tempdir().unwrap();
    let (terminals, _) = open(&dir);
    let id = terminals.open_read_only("w3", 10, 4).unwrap();
    terminals
        .append(&id, "👨‍👩‍👧‍👦aaaa".as_bytes())
        .unwrap();
    let snapshot = terminals.snapshot(&id).unwrap();
    let restored = restore_into(&dir, snapshot.cols, snapshot.rows, &STANDARD.decode(snapshot.data).unwrap());
    let live = terminals.read_screen(&id, None).unwrap();
    let restored = terminals.read_screen(&restored, None).unwrap();
    assert_eq!(
        (live.cols, live.rows, restored.cols, restored.rows),
        (10, 4, 10, 4)
    );
    assert_eq!(
        restored.lines, live.lines,
        "the restore changed the screen"
    );
    #[cfg(feature = "ghostty-vt")]
    {
        // The cluster holds one wide cell, so the line after it stays put.
        assert_eq!(restored.lines, ["👨‍👩‍👧‍👦aaaa"]);
    }
    #[cfg(not(feature = "ghostty-vt"))]
    {
        // vt100 spreads the cluster over four cells and wraps the line.
        assert_eq!(restored.lines, ["👨‍👩‍👧‍👦aa", "aa"]);
    }
}

#[tokio::test]
async fn w3_marks_status_and_pictures_reach_a_restored_screen_whole() {
    let dir = tempfile::tempdir().unwrap();
    let (terminals, _) = open(&dir);
    let mut changes = terminals.subscribe_status();
    let png = b"\x89PNG\r\n\x1a\none-cell";
    let bytes = [
        &b"\x1b]133;A\x07"[..],
        b"\x1b]7501;state=done:id=build:progress=40\x1b\\",
        &b"\x1b_Ga=T,t=d,f=100,i=3;"[..],
        STANDARD.encode(png).as_bytes(),
        b"\x1b\\picture-ready\r\n",
    ]
    .concat();
    let bin = dir.path().join("fixture.bin");
    std::fs::write(&bin, bytes).unwrap();
    let mut spawned = terminals
        .spawn(sh(dir.path(), &format!("cat '{}'", bin.display())))
        .await
        .unwrap();
    let (printed, _) = until_exit(&mut spawned).await;
    assert!(!printed.contains("\x1b_G"), "the picture bytes are cut");
    let picture = printed
        .split("\x1b]7503;")
        .nth(1)
        .unwrap()
        .split("\x1b\\")
        .next()
        .unwrap()
        .to_owned();
    assert!(picture.starts_with("picture;i=3;"), "{picture}");
    let path = picture
        .split(';')
        .find_map(|field| field.strip_prefix("path="))
        .unwrap();
    assert_eq!(std::fs::read(path).unwrap(), png);
    let reported = changes
        .try_recv()
        .ok()
        .map(|change| change.records.iter().any(|r| r.id == "build"))
        .unwrap_or(false);
    assert!(reported, "the 7501 record reached the status bus");

    let snapshot = terminals.snapshot(&spawned.id).unwrap();
    assert!(snapshot.pictures.unwrap().contains_key("3"));
    let restored = restore_into(
        &dir,
        snapshot.cols,
        snapshot.rows,
        &STANDARD.decode(snapshot.data).unwrap(),
    );
    let live = terminals.read_screen(&spawned.id, None).unwrap();
    let screen = terminals.read_screen(&restored, None).unwrap();
    assert_eq!(screen.lines, live.lines, "the restore changed the screen");
    assert_eq!(screen.lines, ["picture-ready"]);
}
