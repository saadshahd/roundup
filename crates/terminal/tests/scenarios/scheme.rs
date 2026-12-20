use crate::common::{PATIENCE, drain, open, sh};
use contracts::terminal::{Scheme, SchemeParams};
use terminal::{Output, Spawned};

fn params(scheme: Scheme) -> SchemeParams {
    let (background, foreground) = match scheme {
        Scheme::Light => ("#ffffff", "#1d1d1f"),
        Scheme::Dark => ("#1c1c1e", "#f5f5f7"),
    };
    SchemeParams {
        scheme,
        background: background.into(),
        foreground: foreground.into(),
    }
}

fn script(first: &str) -> String {
    format!(
        r"stty raw -echo min 0 time 10; printf '{first}'; echo ready; dd bs=1 count=200 2>/dev/null | od -An -v -tx1"
    )
}

async fn until_ready(spawned: &mut Spawned) {
    let mut printed = String::new();
    tokio::time::timeout(PATIENCE, async {
        while !printed.contains("ready") {
            if let Output::Bytes { bytes, .. } =
                spawned.output.next().await.expect("the program stays up")
            {
                printed.push_str(&String::from_utf8_lossy(&bytes));
            }
        }
    })
    .await
    .expect("the program prints ready");
}

async fn typed_back(spawned: &mut Spawned) -> String {
    let rest = drain(&mut spawned.output).await;
    rest.rsplit("ready")
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .collect()
}

const OSC_11_QUERY: &str = r"\033]11;?\033\\\033[c";

fn hex(bytes: &str) -> String {
    bytes.bytes().map(|byte| format!("{byte:02x}")).collect()
}

#[tokio::test]
async fn x17_a_colour_query_gets_one_reply_in_the_current_scheme() {
    let dir = tempfile::tempdir().unwrap();
    let (terminals, _) = open(&dir);
    for (scheme, background) in [
        (Scheme::Light, "ffff/ffff/ffff"),
        (Scheme::Dark, "1c1c/1c1c/1e1e"),
    ] {
        terminals.set_scheme(params(scheme)).await.unwrap();
        let mut spawned = terminals
            .spawn(sh(dir.path(), &script(OSC_11_QUERY)))
            .await
            .unwrap();
        let expected = hex(&format!("\x1b]11;rgb:{background}\x1b\\\x1b[?62;22c"));
        assert_eq!(typed_back(&mut spawned).await, expected);
    }
}

#[tokio::test]
async fn u5984h_the_terminal_names_ghostty_marked_roundup_once() {
    let dir = tempfile::tempdir().unwrap();
    let (terminals, _) = open(&dir);
    terminals.set_scheme(params(Scheme::Dark)).await.unwrap();
    let mut spawned = terminals
        .spawn(sh(dir.path(), &script(r"\033[>q\033[c")))
        .await
        .unwrap();
    assert_eq!(
        typed_back(&mut spawned).await,
        hex("\x1bP>|ghostty (roundup)\x1b\\\x1b[?62;22c")
    );
}

#[tokio::test]
async fn x17_no_scheme_set_means_no_reply() {
    let dir = tempfile::tempdir().unwrap();
    let (terminals, _) = open(&dir);
    let mut spawned = terminals
        .spawn(sh(dir.path(), &script(OSC_11_QUERY)))
        .await
        .unwrap();
    assert_eq!(typed_back(&mut spawned).await, "");
}

#[tokio::test]
async fn x17_a_switch_sends_one_notice_to_programs_that_asked_for_them() {
    let dir = tempfile::tempdir().unwrap();
    let (terminals, _) = open(&dir);
    terminals.set_scheme(params(Scheme::Light)).await.unwrap();
    let mut subscribed = terminals
        .spawn(sh(dir.path(), &script(r"\033[?2031h")))
        .await
        .unwrap();
    let mut silent = terminals.spawn(sh(dir.path(), &script(""))).await.unwrap();
    until_ready(&mut subscribed).await;
    until_ready(&mut silent).await;

    terminals.set_scheme(params(Scheme::Dark)).await.unwrap();
    terminals.set_scheme(params(Scheme::Dark)).await.unwrap();

    assert_eq!(typed_back(&mut subscribed).await, "1b5b3f3939373b316e");
    assert_eq!(typed_back(&mut silent).await, "");
}

#[tokio::test]
async fn x20_a_colour_query_after_a_switch_gets_the_new_colours() {
    const QUERY: &str = r"\033]11;?\033\\\033]10;?\033\\";
    let ask =
        format!("printf '{QUERY}'; dd bs=1 count=50 2>/dev/null | od -An -v -tx1 | tr -d ' \\n'");
    let program = format!(
        "stty raw -echo min 0 time 10; {ask}; echo ready; stty min 1 time 0; \
         dd bs=1 count=1 2>/dev/null >/dev/null; stty min 0 time 10; {ask}"
    );
    let reply = |scheme: Scheme| {
        let (background, foreground) = match scheme {
            Scheme::Light => ("ffff/ffff/ffff", "1d1d/1d1d/1f1f"),
            Scheme::Dark => ("1c1c/1c1c/1e1e", "f5f5/f5f5/f7f7"),
        };
        hex(&format!(
            "\x1b]11;rgb:{background}\x1b\\\x1b]10;rgb:{foreground}\x1b\\"
        ))
    };
    let dir = tempfile::tempdir().unwrap();
    let (terminals, _) = open(&dir);
    for (first, then) in [(Scheme::Dark, Scheme::Light), (Scheme::Light, Scheme::Dark)] {
        terminals.set_scheme(params(first)).await.unwrap();
        let mut spawned = terminals.spawn(sh(dir.path(), &program)).await.unwrap();
        let mut printed = String::new();
        tokio::time::timeout(PATIENCE, async {
            while !printed.contains("ready") {
                if let Output::Bytes { bytes, .. } = spawned.output.next().await.unwrap() {
                    printed.push_str(&String::from_utf8_lossy(&bytes));
                }
            }
        })
        .await
        .unwrap();
        assert!(printed.contains(&reply(first)), "{printed:?}");

        terminals.set_scheme(params(then)).await.unwrap();
        terminals.write(&spawned.id, b"g").await.unwrap();

        assert_eq!(typed_back(&mut spawned).await, reply(then));
    }
}

#[tokio::test]
async fn x21_a_mode_2031_query_reports_whether_notices_are_on() {
    let dir = tempfile::tempdir().unwrap();
    let (terminals, _) = open(&dir);
    terminals.set_scheme(params(Scheme::Dark)).await.unwrap();
    let mut spawned = terminals
        .spawn(sh(
            dir.path(),
            &script(r"\033[?2031$p\033[?2031h\033[?2031$p\033[c"),
        ))
        .await
        .unwrap();
    assert_eq!(
        typed_back(&mut spawned).await,
        hex("\x1b[?2031;2$y\x1b[?2031;1$y\x1b[?62;22c")
    );
}

#[tokio::test]
async fn x17_a_colour_that_is_not_hex_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (terminals, _) = open(&dir);
    let mut bad = params(Scheme::Light);
    bad.background = "white".into();
    assert!(terminals.set_scheme(bad).await.is_err());
}

#[tokio::test]
async fn z3799g_scheme_hex_keeps_its_input_language() {
    let dir = tempfile::tempdir().unwrap();
    let (terminals, _) = open(&dir);
    let mut mixed = params(Scheme::Light);
    mixed.background = "#AbCdEf".into();
    assert!(terminals.set_scheme(mixed).await.is_ok());
    for refused in [
        "#fff",
        "ffffff",
        "#ffffff00",
        "#gggggg",
        "#ffffé",
        "# fffff",
        "#+fffff",
    ] {
        let mut bad = params(Scheme::Light);
        bad.foreground = refused.into();
        assert!(terminals.set_scheme(bad).await.is_err(), "{refused:?}");
    }
}

#[tokio::test]
async fn u5984a_a_kitty_query_gets_no_reply() {
    let dir = tempfile::tempdir().unwrap();
    let (terminals, _) = open(&dir);
    terminals.set_scheme(params(Scheme::Dark)).await.unwrap();
    let batch =
        r"\033[?2026\$p\033_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\033\\\033[16t\033[?1016\$p\033[c";
    let mut spawned = terminals
        .spawn(sh(dir.path(), &script(batch)))
        .await
        .unwrap();
    assert_eq!(
        typed_back(&mut spawned).await,
        hex("\x1b[6;0;0t\x1b[?62;22c")
    );
}

#[tokio::test]
async fn u7029_the_daemon_sends_no_pixel_size_reply() {
    let dir = tempfile::tempdir().unwrap();
    let (terminals, _) = open(&dir);
    let mut spawned = terminals
        .spawn(sh(dir.path(), &script(r"\033[14t\033[16t")))
        .await
        .unwrap();
    assert_eq!(
        typed_back(&mut spawned).await,
        hex("\x1b[4;0;0t\x1b[6;0;0t")
    );
}

#[tokio::test]
async fn u7029c_a_reattach_after_a_restart_gives_the_core_a_zero_cell() {
    let dir = tempfile::tempdir().unwrap();
    let (terminals, _) = open(&dir);
    terminals.keep_programs_across_restarts().unwrap();
    let spawned = terminals.spawn(sh(dir.path(), "sleep 60")).await.unwrap();
    let (core_id, adopted) = terminals.core_record(&spawned.id).unwrap().unwrap();
    terminals.restart_core().await.unwrap();
    terminals.reattach(&core_id, adopted, None).await.unwrap();
    let log = terminals.scratch_file("herdr-core-displays").unwrap();
    let displays: Vec<serde_json::Value> = std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    assert_eq!(displays.len(), 2, "{displays:?}");
    for display in displays {
        assert_eq!(display["cell"], serde_json::json!([0, 0]));
    }
}

#[tokio::test]
async fn u6144b_a_terminal_claims_only_this_emulator() {
    let dir = tempfile::tempdir().unwrap();
    let (terminals, _) = open(&dir);
    let mut params = sh(
        dir.path(),
        r#"echo "term=$TERM program=${TERM_PROGRAM-none} version=${TERM_PROGRAM_VERSION-none} kitty=${KITTY_WINDOW_ID-none} images=${CLAUDE_CODE_FORCE_TERMINAL_IMAGES-none}""#,
    );
    params.env.insert("TERM".into(), "xterm-ghostty".into());
    params.env.insert("TERM_PROGRAM".into(), "ghostty".into());
    params.env.insert("TERM_PROGRAM_VERSION".into(), "1".into());
    params.env.insert("KITTY_WINDOW_ID".into(), "1".into());
    params
        .env
        .insert("CLAUDE_CODE_FORCE_TERMINAL_IMAGES".into(), "1".into());
    let mut spawned = terminals.spawn(params).await.unwrap();
    let printed = drain(&mut spawned.output).await;
    assert!(
        printed.contains(
            "term=xterm-256color program=ghostty version=(roundup) kitty=none images=none"
        ),
        "{printed:?}"
    );
}

#[tokio::test]
async fn u6418a_a_terminal_carries_the_force_sync_variable() {
    let dir = tempfile::tempdir().unwrap();
    let (terminals, _) = open(&dir);
    let mut params = sh(
        dir.path(),
        r#"echo "sync=${CLAUDE_CODE_FORCE_SYNC_OUTPUT-none}""#,
    );
    params
        .env
        .insert("CLAUDE_CODE_FORCE_SYNC_OUTPUT".into(), "0".into());
    let mut spawned = terminals.spawn(params).await.unwrap();
    let printed = drain(&mut spawned.output).await;
    assert!(printed.contains("sync=1"), "{printed:?}");
}
