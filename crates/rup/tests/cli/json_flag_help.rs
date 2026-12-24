use super::*;

#[tokio::test]
async fn i10569a_extras_help_shows_the_object_shape() {
    let dir = tempfile::tempdir().unwrap();
    let run = on(&dir.path().join("none"));
    let shape = r#"{"mcp":["atlassian"],"skills":[],"plugins":[]}"#;
    for args in [
        &["help", "agent", "spawn"][..],
        &["help", "agent", "extras-add"],
        &["agent", "spawn", "--help"],
        &["agent", "extras-add", "--help"],
    ] {
        let text = out(&run.rup(args).await);
        assert!(text.contains(&format!("(JSON, e.g. {shape})")), "{args:?}");
        assert!(text.contains(&format!("--extras '{shape}'")), "{args:?}");
    }
}

#[tokio::test]
async fn i10569a_an_array_for_extras_names_the_object_shape() {
    let dir = tempfile::tempdir().unwrap();
    let run = on(&dir.path().join("none"));
    let output = run
        .rup(&["agent", "spawn", "/tmp", "--extras", r#"["atlassian"]"#])
        .await;
    assert_eq!(code(&output), 1);
    assert!(
        err(&output).starts_with(
            "rup: invalid params: --extras takes an object such as {\"mcp\":[\"atlassian\"]}, not an array (INVALID_PARAMS)\n"
        ),
        "{}",
        err(&output)
    );
}

#[tokio::test]
async fn i10569b_report_help_shows_each_json_flag_example() {
    let dir = tempfile::tempdir().unwrap();
    let text = out(&on(&dir.path().join("none"))
        .rup(&["help", "message", "report"])
        .await);
    let example = text.rsplit("Example:\n").next().unwrap();
    for flag in ["--target '{", "--state", "--check '{"] {
        assert!(example.contains(flag), "{flag} in {example}");
        let at = text.find(flag.split(' ').next().unwrap()).unwrap();
        assert!(text[at..].contains("(JSON, e.g. "), "{flag}");
    }
    let json_after = |flag: &str| {
        let rest = &example[example.find(flag).unwrap() + flag.len() + 2..];
        let end = rest.find("' --").or_else(|| rest.rfind('\'')).unwrap();
        serde_json::from_str::<Value>(&rest[..end]).unwrap()
    };
    let params = json!({
        "project": "p", "id": "me", "key": "k", "delivery": "d", "result": "r", "next": "n",
        "target": json_after("--target"), "state": "reported",
        "check": json_after("--check"),
    });
    serde_json::from_value::<contracts::message::ReportParams>(params).unwrap();
}

#[tokio::test]
async fn i10569b_a_bare_string_target_names_the_object_shape() {
    let dir = tempfile::tempdir().unwrap();
    let output = on(&dir.path().join("none"))
        .rup(&[
            "message",
            "report",
            "k",
            "d",
            "r",
            "n",
            "--target",
            r#""4292""#,
            "--state",
            r#""reported""#,
            "--check",
            r#"{"kind":"unsupported","source":"s"}"#,
        ])
        .await;
    assert_eq!(code(&output), 1);
    assert!(
        err(&output).contains(
            r#"--target takes an object such as {"id":"...","revision":"..."}, not a string"#
        ),
        "{}",
        err(&output)
    );
}

#[tokio::test]
async fn i13_an_order_without_kind_names_the_kinds() {
    let project = start_daemon().await;
    let cwd = tempfile::tempdir().unwrap();
    let output = on(&project.socket)
        .rup(&[
            "agent",
            "spawn",
            cwd.path().to_str().unwrap(),
            "--order",
            r#"{"ask":"x","limits":[]}"#,
        ])
        .await;
    assert_eq!(code(&output), 1);
    let text = err(&output);
    let next = text.lines().nth(1).unwrap_or_default();
    assert!(
        next.contains("kind") && next.contains("work") && next.contains("clarification"),
        "{text}"
    );
}

#[tokio::test]
async fn rp3_the_report_help_example_parses_with_pad_pick() {
    let dir = tempfile::tempdir().unwrap();
    let text = out(&on(&dir.path().join("none"))
        .rup(&["help", "message", "report"])
        .await);
    let example = text.rsplit("Example:\n").next().unwrap();
    let rest = &example[example.find("--check").unwrap() + "--check".len() + 2..];
    let end = rest.find("' --").or_else(|| rest.rfind('\'')).unwrap();
    let shown: Value = serde_json::from_str(&rest[..end]).unwrap();
    let report = |check: Value| {
        serde_json::from_value::<contracts::message::ReportParams>(json!({
            "project": "p", "id": "me", "key": "k", "delivery": "d", "result": "r", "next": "n",
            "target": {"id": "t", "revision": "1"}, "state": "reported", "check": check,
        }))
    };
    report(shown).unwrap();
    report(json!({"kind": "pad-pick", "pad": "notes", "block": "pick 1 under “Colors”"})).unwrap();
    let flag = text.rfind("--check <").unwrap();
    let described = text[flag..].split("\n\n").next().unwrap();
    assert!(described.contains("pad-pick"), "{text}");
}
