use super::*;

fn filed_body(text: &str) -> String {
    format!(
        "## What happened\n{text}\n\n## Done when\nThe behaviour above no longer happens; a scenario and a test name it.\n\n## Diagnostics\n- {VERSIONS}\n{DIAGNOSTICS}",
    )
}

fn creates(s: &Setup) -> Vec<String> {
    argv(s)
        .into_iter()
        .filter(|line| line.starts_with("issue create"))
        .collect()
}

#[tokio::test]
async fn u7210c_send_runs_one_issue_create_with_the_work_order_body_on_stdin() {
    let s = setup(&gh_of("2.103.3"));
    let filed = call(&s.daemon, "feedback.send", send("the Rail jumps")).await;
    assert_eq!(
        filed,
        json!({"number": 7300, "url": "https://github.com/o/r/issues/7300"})
    );
    let creates = creates(&s);
    assert_eq!(creates.len(), 1);
    assert_eq!(
        creates[0],
        "issue create --repo saadshahd/roundup --title the Rail jumps --body-file -"
    );
    let stdin = std::fs::read_to_string(s.bin.path().join("gh.stdin")).unwrap();
    assert_eq!(stdin, filed_body("the Rail jumps"));
}

#[tokio::test]
async fn u7210c_the_title_is_the_first_line_cut_to_70_characters() {
    let s = setup(&gh_of("2.103.3"));
    let long = format!("\n  hello  \n{}", "x".repeat(80));
    call(&s.daemon, "feedback.send", send(&long)).await;
    let cut = format!("{}\nsecond", "y".repeat(80));
    call(&s.daemon, "feedback.send", send(&cut)).await;
    let creates = creates(&s);
    assert!(creates[0].contains("--title hello --body-file -"));
    assert!(creates[1].contains(&format!("--title {} --body-file -", "y".repeat(70))));
    let blank = call_as(&s.daemon, Actor::user(), "feedback.send", send(" \n "))
        .await
        .unwrap_err();
    assert_eq!(blank.code, code::INVALID_PARAMS);
    assert_eq!(argv(&s).len(), 2, "a blank text runs no gh");
}

#[tokio::test]
async fn fb11_the_filed_body_holds_the_diagnostics_and_the_log_is_redacted() {
    let s = setup(&gh_of("2.103.3"));
    let log = "t INFO a one\nt INFO b /Users/dev/secret ghp_abc123 Bearer abc.def\n";
    let root = s.daemon.data_dir.ancestors().nth(2).unwrap().to_owned();
    std::fs::write(root.join("rupd.log"), log).unwrap();
    let check = call(&s.daemon, "feedback.check", json!(null)).await;
    let diagnostics = check["diagnostics"].as_str().unwrap();
    assert!(diagnostics.starts_with("- Agents running: 0\n"));
    assert!(diagnostics.contains("t INFO a one\nt INFO b ~/secret [redacted] Bearer [redacted]\n"));
    assert!(!diagnostics.contains("ghp_abc123") && !diagnostics.contains("abc.def"));
}

#[test]
fn fb11_the_log_tail_keeps_only_the_newest_lines() {
    let log: String = (0..100).map(|n| format!("line {n}\n")).collect();
    let tail = log_tail(&log);
    assert_eq!((tail.len(), tail[0].as_str()), (LOG_LINES, "line 70"));
}

#[tokio::test]
async fn u7210c_a_failure_names_gh_with_its_first_stderr_line() {
    let s = setup(
        r#"case "$1" in --version) echo "gh version 2.103.3";; *) echo 'HTTP 401: Bad credentials' >&2; echo second >&2; exit 1;; esac"#,
    );
    let err = call_as(
        &s.daemon,
        Actor::user(),
        "feedback.send",
        send("the Rail jumps"),
    )
    .await
    .unwrap_err();
    assert_eq!(err.message, "gh: HTTP 401: Bad credentials");
}

#[tokio::test]
async fn u7210c_no_token_variable_is_set_or_read() {
    let s = setup(&format!("env > \"$0.env\"; {}", gh_of("2.103.3")));
    call(&s.daemon, "feedback.send", send("the Rail jumps")).await;
    let env = std::fs::read_to_string(s.bin.path().join("gh.env")).unwrap();
    for name in ["GH_TOKEN", "GITHUB_TOKEN"] {
        let seen = env.lines().any(|l| l.starts_with(&format!("{name}=")));
        assert_eq!(
            seen,
            std::env::var_os(name).is_some(),
            "{name} is the Daemon's own"
        );
    }
    let body = std::fs::read_to_string(s.bin.path().join("gh.stdin")).unwrap();
    assert!(!body.contains("GH_TOKEN=") && !body.contains("GITHUB_TOKEN="));
}

#[tokio::test]
async fn u7210c_an_agent_is_forbidden() {
    let s = setup(&gh_of("2.103.3"));
    let agent = || Actor {
        kind: ActorKind::Agent,
        id: "a1".into(),
        parent: None,
    };
    for (method, params) in [
        ("feedback.send", send("the Rail jumps")),
        ("feedback.check", json!(null)),
    ] {
        let err = call_as(&s.daemon, agent(), method, params)
            .await
            .unwrap_err();
        assert_eq!(err.code, code::FORBIDDEN);
    }
    assert!(argv(&s).is_empty());
}

#[tokio::test]
async fn u7210e_check_names_a_missing_gh_a_signed_out_gh_and_a_ready_one() {
    let s = setup(&gh_of("2.103.3"));
    let ready = call(&s.daemon, "feedback.check", json!(null)).await;
    assert_eq!(ready["gh"], json!("ready"));
    assert_eq!(argv(&s), ["--version", "auth status"], "no token is read");

    let s = setup(
        r#"case "$1" in --version) echo "gh version 2.102.0";; *) echo 'You are not logged into any GitHub hosts.' >&2; exit 1;; esac"#,
    );
    let out = call(&s.daemon, "feedback.check", json!(null)).await;
    assert_eq!(out["gh"], json!("signed-out"));

    let s = setup("exit 0");
    FAKE.with(|f| *f.borrow_mut() = Some("/nonexistent/gh".into()));
    let missing = call(&s.daemon, "feedback.check", json!(null)).await;
    assert_eq!(missing["gh"], json!("missing"));
}

fn gh_viewing(state: &str) -> String {
    format!(
        r#"case "$1 $2" in
"--version ") echo "gh version 2.103.3";;
"issue view") echo '{{"state":"{state}","url":"https://github.com/o/r/issues/12"}}';;
*) echo https://github.com/o/r/issues/7300;;
esac"#
    )
}

fn comments(s: &Setup) -> Vec<String> {
    argv(s)
        .into_iter()
        .filter(|line| line.starts_with("issue comment"))
        .collect()
}

fn send_to(issue: u64) -> Value {
    let mut p = send("terminal_open failed");
    p["issue"] = json!(issue);
    p
}

#[tokio::test]
async fn af4_send_with_an_issue_runs_one_issue_comment() {
    let s = setup(&gh_viewing("OPEN"));
    let filed = call(&s.daemon, "feedback.send", send_to(12)).await;
    assert_eq!(
        filed,
        json!({"number": 12, "url": "https://github.com/o/r/issues/12"})
    );
    assert_eq!(
        comments(&s),
        ["issue comment 12 --repo saadshahd/roundup --body-file -"]
    );
    assert!(creates(&s).is_empty());
    let stdin = std::fs::read_to_string(s.bin.path().join("gh.stdin")).unwrap();
    assert_eq!(stdin, filed_body("terminal_open failed"));
}

#[tokio::test]
async fn af4_a_closed_issue_files_a_new_one() {
    let s = setup(&gh_viewing("CLOSED"));
    let filed = call(&s.daemon, "feedback.send", send_to(12)).await;
    assert_eq!(filed["number"], 7300);
    assert!(comments(&s).is_empty());
    assert_eq!(creates(&s).len(), 1);
}

#[tokio::test]
async fn af4_send_without_an_issue_runs_one_issue_create() {
    let s = setup(&gh_viewing("OPEN"));
    call(&s.daemon, "feedback.send", send("terminal_open failed")).await;
    assert_eq!(creates(&s).len(), 1);
    assert!(comments(&s).is_empty());
    assert_eq!(argv(&s).len(), 1, "no Issue is read without a number");
}
