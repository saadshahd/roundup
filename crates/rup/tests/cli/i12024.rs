use super::*;

#[tokio::test]
async fn i12024a_an_extra_id_names_how_many_the_command_takes() {
    let dir = tempfile::tempdir().unwrap();
    let run = on(&dir.path().join("none"));
    for (args, says) in [
        (&["agent", "stop", "1", "2"][..], "agent stop takes one id"),
        (
            &["agent", "digest", "1"],
            "agent digest takes no ids; it covers the Door's own children",
        ),
    ] {
        let output = run.rup(args).await;
        assert_eq!(code(&output), 2, "{args:?}");
        assert!(out(&output).is_empty(), "{args:?}");
        let text = err(&output);
        assert!(text.contains(says), "{text}");
        assert!(
            text.contains(&format!("Usage: rup {}", args[..2].join(" "))),
            "{text}"
        );
        assert!(!text.contains("unexpected argument"), "{text}");
    }
}

const VERDICTS: &str = r#"[{"fact":1,"kind":"held"}]"#;

#[tokio::test]
async fn i12024b_check_report_help_and_missing_verdicts_show_a_verdict_example() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("s.sock");
    let mut seen = stand_in(&socket, false, Vec::new(), &[]);
    let run = on(&socket);
    let mut example = String::new();
    for args in [
        &["agent", "check-report", "--help"][..],
        &["help", "agent", "check-report"],
    ] {
        let output = run.rup(args).await;
        assert_eq!(code(&output), 0, "{args:?}");
        assert!(err(&output).is_empty(), "{args:?}");
        let text = out(&output);
        assert!(text.contains("`fact` is a number"), "{text}");
        assert!(text.contains("`held`, `drifted` or `clashed`"), "{text}");
        example = text
            .lines()
            .find(|line| line.trim_start().starts_with("rup agent check-report"))
            .unwrap()
            .trim()
            .to_owned();
    }
    assert!(example.contains(VERDICTS), "{example}");
    let missing = run.rup(&["agent", "check-report", "646", "--json"]).await;
    assert_eq!(code(&missing), 2);
    let error = json_error(&missing);
    assert!(error["message"].as_str().unwrap().contains("--verdicts"));
    assert!(error["hint"].as_str().unwrap().contains(VERDICTS));
    let plain = err(&run.rup(&["agent", "check-report", "646"]).await);
    assert!(
        plain.contains("--verdicts") && plain.contains(VERDICTS),
        "{plain}"
    );

    let output = run
        .rup(&["agent", "check-report", "646", "--verdicts", VERDICTS])
        .await;
    assert_eq!(code(&output), 0, "{}", err(&output));
    let params = request_of(&mut seen, "agent.checkReport").await;
    assert_eq!(
        params["verdicts"],
        serde_json::from_str::<Value>(VERDICTS).unwrap()
    );
}

#[tokio::test]
async fn i12024c_a_bad_verdicts_value_shows_the_expected_shape() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("s.sock");
    let mut seen = stand_in(&socket, false, Vec::new(), &[]);
    let run = on(&socket);
    for bad in ["x", "{}", r#"[{"kind":"held"}]"#] {
        let output = run
            .rup(&["agent", "check-report", "646", "--verdicts", bad])
            .await;
        assert_eq!(code(&output), 2, "{bad}");
        assert!(out(&output).is_empty(), "{bad}");
        let text = err(&output);
        assert!(
            text.contains(&format!("expected a JSON array like {VERDICTS}")),
            "{bad}: {text}"
        );
    }
    let text = err(&run
        .rup(&["agent", "check-report", "646", "--verdicts", "x"])
        .await);
    assert!(text.contains("expected value at line 1 column 1"), "{text}");
    assert!(seen.try_recv().is_err(), "a request reached the Daemon");
}

fn json_error(output: &std::process::Output) -> Value {
    let text = err(output);
    assert_eq!(text.lines().count(), 1, "{text}");
    assert!(out(output).is_empty());
    serde_json::from_str::<Value>(&text).unwrap()["error"].clone()
}

#[tokio::test]
async fn i12024d_json_errors_are_one_json_line_on_stderr() {
    let project = start_daemon().await;
    let run = on(&project.socket);
    let usage = run.rup(&["agent", "stop", "1", "2", "--json"]).await;
    assert_eq!(code(&usage), 2);
    let error = json_error(&usage);
    assert_eq!(error["code"], "USAGE");
    assert!(error["message"].as_str().unwrap().contains("takes one id"));

    let refused = run.rup(&["pad", "read", "missing", "--json"]).await;
    assert_eq!(code(&refused), 1);
    let error = json_error(&refused);
    assert_eq!(error["code"], "NOT_FOUND");
    assert_eq!(error["hint"], "list them with `rup pad list`");

    let unknown = run.rup(&["--json", "terminal", "list"]).await;
    assert_eq!(code(&unknown), 2);
    assert_eq!(
        json_error(&unknown)["message"],
        "unknown command \"terminal list\""
    );

    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("absent.sock");
    let gone = on(&socket).rup(&["pad", "list", "--json"]).await;
    assert_eq!(code(&gone), 1);
    let error = json_error(&gone);
    assert_eq!(error["code"], "NO_DAEMON");
    assert_eq!(error["hint"], socket.display().to_string());

    let plain = run.rup(&["pad", "read", "missing"]).await;
    assert!(err(&plain).starts_with("rup: ") && err(&plain).lines().count() == 2);
}

#[tokio::test]
async fn i12024e_unknown_terminal_list_names_the_command_that_lists_terminals() {
    let dir = tempfile::tempdir().unwrap();
    let run = on(&dir.path().join("none"));
    let output = run.rup(&["terminal", "list"]).await;
    assert_eq!(code(&output), 2);
    let lines: Vec<String> = err(&output).lines().map(str::to_owned).collect();
    assert_eq!(lines[0], "rup: unknown command \"terminal list\"");
    assert_eq!(
        lines[1],
        "Terminals are listed by \"rup rail tree\": each Agent's node holds its terminal_id"
    );
    let json = run.rup(&["terminal", "list", "--json"]).await;
    let error = json_error(&json);
    assert!(error["hint"].as_str().unwrap().starts_with(&lines[1]));
}
