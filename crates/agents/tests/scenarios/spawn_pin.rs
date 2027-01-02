use contracts::agent::{Order, Pin};
use rpc::code;
use serde_json::{Value, json};

use crate::common::{Fixture, star, until_file};
use crate::orders::{full_order, recording, signal, spawn_by};

const ORDER: &str = "port the parser\n\nDone when: the parser tests pass\n\nLimits:\n- touch no CI file\n- do not push";
const HINT: &str = r#"When done, call `message_report` with {"key":"report-1","delivery":"1","target":{"id":"<what you changed>","revision":"<its revision>"},"result":"<what you did>","next":"<what comes next, or empty>","state":"reported","check":{"kind":"unsupported","source":"<what you checked>"}}; add `output` only when you published a Deliverable. When your order has "Done when", set `check` to the proof that meets it: `pr-checks` with the repository, number and head for a PR's checks; `publication` with its digest, plus `output`, for a published file or Pad revision; `pad-pick` with the Pad and block for the user's pick in a Pad; else `unsupported`, naming what was checked. `result` and `next` take at most 8192 bytes each, and each of `caveats` at most 1024; a longer one is refused. A key is spent once used: a changed report for the same delivery takes `report-1-2`, `-3` and so on. Then end."#;

fn pin(facts: &[&str], draft: Option<&str>) -> Pin {
    Pin {
        facts: facts.iter().map(|fact| (*fact).to_owned()).collect(),
        draft: draft.map(str::to_owned),
    }
}

async fn child_with(f: &Fixture, pin: Option<&Pin>) -> String {
    let parent = f.workstream("team", None).await;
    let mut params = json!({"order": full_order()});
    if let Some(pin) = pin {
        params["pin"] = serde_json::to_value(pin).unwrap();
    }
    spawn_by(f, &parent, params).await.unwrap().base.id
}

async fn first_steer(f: &Fixture, child: &str) -> String {
    until_file(&f.dir.path().join("ready")).await;
    star(f.dir.path());
    signal(f, child, "SessionStart").await;
    f.until_inbox(1).await.remove(0).1
}

#[tokio::test]
async fn a8645e_a_spawned_child_holds_the_pin_byte_for_byte() {
    let f = Fixture::running("sleep 30");
    let given = pin(
        &["  fact one\n", "факт два \u{1f600}", ""],
        Some("https://x/y z"),
    );
    let child = child_with(&f, Some(&given)).await;
    assert_eq!(f.agents.pin(&child).await.unwrap(), Some(given));

    let empty = pin(&[], None);
    let other = child_with(&f, Some(&empty)).await;
    assert_eq!(f.agents.pin(&other).await.unwrap(), Some(empty));
}

#[tokio::test]
async fn a8645e_the_pin_survives_reopen() {
    let f = Fixture::running("sleep 30");
    let given = pin(&["a", "b"], Some("link"));
    let child = child_with(&f, Some(&given)).await;
    let f = f.reopen();
    assert_eq!(f.agents.pin(&child).await.unwrap(), Some(given));
}

#[tokio::test]
async fn a8645e_a_user_started_agent_has_no_pin() {
    let f = Fixture::running("sleep 30");
    let user = f.spawn(None, Some("do it")).await.unwrap();
    assert_eq!(f.agents.pin(&user.id).await.unwrap(), None);
    let child = child_with(&f, None).await;
    assert_eq!(f.agents.pin(&child).await.unwrap(), None);
}

#[tokio::test]
async fn a8645f_the_steer_ends_with_the_pin_line() {
    let f = recording();
    let child = child_with(&f, Some(&pin(&["a", "b", "c"], Some("link")))).await;
    assert_eq!(
        first_steer(&f, &child).await,
        format!(
            "{ORDER}\n\n{HINT}\n\nPinned: 3 facts and a draft. Read them with agent_context before you start."
        )
    );
}

#[tokio::test]
async fn a8645f_the_line_counts_one_fact_and_leaves_out_an_absent_draft() {
    let f = recording();
    let child = child_with(&f, Some(&pin(&["a"], None))).await;
    assert_eq!(
        first_steer(&f, &child).await,
        format!(
            "{ORDER}\n\n{HINT}\n\nPinned: 1 fact. Read them with agent_context before you start."
        )
    );
    let g = recording();
    let child = child_with(&g, Some(&pin(&[], Some("link")))).await;
    assert_eq!(
        first_steer(&g, &child).await,
        format!(
            "{ORDER}\n\n{HINT}\n\nPinned: a draft. Read it with agent_context before you start."
        )
    );
}

fn order_detailed(details: String) -> Value {
    json!({"prompt": details, "order": {"kind": "work", "ask": "port the parser", "done": "the parser tests pass", "limits": ["touch no CI file", "do not push"]}})
}

#[tokio::test]
async fn fpc3_a_pin_line_over_the_limit_is_refused_at_the_spawn() {
    let f = recording();
    let parent = f.workstream("team", None).await;
    let mut params = order_detailed("p".repeat(8067));
    params["pin"] = serde_json::to_value(pin(&["a"], None)).unwrap();
    let before = f.tree().await.len();
    let err = spawn_by(&f, &parent, params).await.unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    assert!(err.message.contains("body must be 1 to 8192 bytes"));
    assert_eq!(f.tree().await.len(), before);

    let g = recording();
    let parent = g.workstream("team", None).await;
    let mut params = order_detailed("p".repeat(4096));
    params["pin"] = serde_json::to_value(pin(&["a"], None)).unwrap();
    let child = spawn_by(&g, &parent, params).await.unwrap().base.id;
    assert!(first_steer(&g, &child).await.ends_with("before you start."));
}

#[tokio::test]
async fn fpc4_a_refused_spawn_names_the_size_of_the_order_text() {
    let f = recording();
    let parent = f.workstream("team", None).await;
    let params = order_detailed("p".repeat(8100));
    let before = f.tree().await.len();
    let err = spawn_by(&f, &parent, params).await.unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    let rest = err
        .message
        .strip_prefix("body must be 1 to 8192 bytes; the order text is ")
        .unwrap();
    let (size, rest) = rest.split_once(" bytes, ").unwrap();
    let size: usize = size.parse().unwrap();
    let lines = "port the parser".len()
        + "\n\nDone when: the parser tests pass".len()
        + "\n\nLimits:\n- touch no CI file\n- do not push".len()
        + "\n\nDetails:\n".len();
    assert!(size >= 8100 + lines, "{size}");
    assert_eq!(rest, format!("{} over", size - 8192));
    assert_eq!(f.tree().await.len(), before);
}

#[tokio::test]
async fn a8645f_a_child_without_a_pin_gets_o9s_steer() {
    let f = recording();
    let child = child_with(&f, None).await;
    assert_eq!(first_steer(&f, &child).await, format!("{ORDER}\n\n{HINT}"));
}

#[tokio::test]
async fn a8645g_the_pin_stays_after_set_order_and_resume() {
    let f = Fixture::running("sleep 30");
    let given = pin(&["a"], Some("link"));
    let child = child_with(&f, Some(&given)).await;
    f.call(
        "agent.setOrder",
        json!({"id": child, "order": Order::work("something else")}),
    )
    .await
    .unwrap();
    assert_eq!(f.agents.pin(&child).await.unwrap(), Some(given.clone()));
    let f = f.reopen();
    assert_eq!(f.agents.pin(&child).await.unwrap(), Some(given));
}

async fn spawn_with_chars(
    f: &Fixture,
    facts: &[usize],
    draft: Option<usize>,
) -> Result<String, rpc::RpcError> {
    let parent = f.workstream("team", None).await;
    let given = Pin {
        facts: facts.iter().map(|n| "é".repeat(*n)).collect(),
        draft: draft.map(|n| "x".repeat(n)),
    };
    let before = f.tree().await;
    let result = spawn_by(f, &parent, json!({"order": full_order(), "pin": given})).await;
    if result.is_err() {
        assert_eq!(f.tree().await, before);
    }
    result.map(|node| node.base.id)
}

#[tokio::test]
async fn a8645h_8000_characters_pass() {
    let f = Fixture::running("sleep 30");
    let child = spawn_with_chars(&f, &[4000, 3000], Some(1000))
        .await
        .unwrap();
    assert_eq!(f.agents.pin(&child).await.unwrap().unwrap().chars(), 8000);
}

#[tokio::test]
async fn a8645h_8001_characters_fail_naming_the_size() {
    let f = Fixture::running("sleep 30");
    let err = spawn_with_chars(&f, &[4000, 3000], Some(1001))
        .await
        .unwrap_err();
    assert_eq!(err.code, rpc::code::INVALID_PARAMS);
    assert!(err.message.contains("8001"), "{}", err.message);
}

#[tokio::test]
async fn a8645h_a_long_pin_is_no_order_error() {
    let f = Fixture::running("sleep 30");
    let child = spawn_with_chars(&f, &[8000], None).await.unwrap();
    assert!(f.agents.pin(&child).await.unwrap().is_some());
}

async fn check(
    f: &Fixture,
    caller: &str,
    child: &str,
    verdicts: Value,
) -> Result<Value, rpc::RpcError> {
    let ctx = rpc::Ctx {
        actor: contracts::Actor {
            kind: contracts::ActorKind::Agent,
            id: caller.into(),
            parent: None,
        },
        ..f.ctx()
    };
    let params = serde_json::from_value(json!({"agent": child, "verdicts": verdicts}))
        .map_err(|err| rpc::RpcError::new(rpc::code::INVALID_PARAMS, err.to_string()))?;
    f.agents
        .check_report(&ctx, params)
        .map(|notes| json!(notes))
}

async fn checks(f: &Fixture, child: &str) -> Value {
    serde_json::to_value(f.agents.pin_checks(child).await.unwrap()).unwrap()
}

async fn pinned_child(f: &Fixture) -> (String, String) {
    let parent = f.workstream("team", None).await;
    let params = json!({"order": full_order(), "pin": pin(&["a", "b", "c"], None)});
    let child = spawn_by(f, &parent, params).await.unwrap().base.id;
    (parent, child)
}

#[tokio::test]
async fn a8646a_a_check_is_recorded_on_the_child_node_per_fact() {
    let f = Fixture::running("sleep 30");
    let (parent, child) = pinned_child(&f).await;
    assert_eq!(checks(&f, &child).await, Value::Null);
    check(
        &f,
        &parent,
        &child,
        json!([
            {"fact": 3, "kind": "clashed", "note": "test vs pick"},
            {"fact": 1, "kind": "held"},
        ]),
    )
    .await
    .unwrap();
    assert_eq!(
        checks(&f, &child).await,
        json!([
            {"fact": 1, "kind": "held"},
            {"fact": 3, "kind": "clashed", "note": "test vs pick"},
        ])
    );
}

#[tokio::test]
async fn a8646a_a_later_held_marks_a_drift_fixed() {
    let f = Fixture::running("sleep 30");
    let (parent, child) = pinned_child(&f).await;
    let drifted = json!([{"fact": 2, "kind": "drifted", "note": "built it"}]);
    check(&f, &parent, &child, drifted).await.unwrap();
    check(&f, &parent, &child, json!([{"fact": 2, "kind": "held"}]))
        .await
        .unwrap();
    assert_eq!(
        checks(&f, &child).await,
        json!([{"fact": 2, "kind": "held", "note": "built it", "fixed": true}])
    );
}

#[tokio::test]
async fn a8654a_a_held_after_a_drift_keeps_the_note_and_sets_fixed() {
    let f = Fixture::running("sleep 30");
    let (parent, child) = pinned_child(&f).await;
    let verdicts = json!([
        {"fact": 1, "kind": "held"},
        {"fact": 2, "kind": "drifted", "note": "built it"},
        {"fact": 3, "kind": "clashed", "note": "test says no"},
    ]);
    check(&f, &parent, &child, verdicts).await.unwrap();
    let held = json!([
        {"fact": 1, "kind": "held"},
        {"fact": 2, "kind": "held"},
        {"fact": 3, "kind": "held"},
    ]);
    check(&f, &parent, &child, held.clone()).await.unwrap();
    check(&f, &parent, &child, held).await.unwrap();
    assert_eq!(
        checks(&f, &child).await,
        json!([
            {"fact": 1, "kind": "held"},
            {"fact": 2, "kind": "held", "note": "built it", "fixed": true},
            {"fact": 3, "kind": "clashed", "note": "test says no"},
        ])
    );
}

#[tokio::test]
async fn a8646a_a_bad_check_changes_nothing() {
    let f = Fixture::running("sleep 30");
    let (parent, child) = pinned_child(&f).await;
    let unpinned = f.spawn(Some(&parent), Some("x")).await.unwrap().id.clone();
    let held = json!([{"fact": 1, "kind": "held"}]);
    let cases = [
        (
            &parent,
            &child,
            json!([{"fact": 4, "kind": "held"}]),
            code::INVALID_PARAMS,
        ),
        (
            &parent,
            &child,
            json!([{"fact": 0, "kind": "held"}]),
            code::INVALID_PARAMS,
        ),
        (
            &parent,
            &child,
            json!([{"fact": 1, "kind": "drifted"}]),
            code::INVALID_PARAMS,
        ),
        (
            &parent,
            &child,
            json!([{"fact": 1, "kind": "clashed", "note": " "}]),
            code::INVALID_PARAMS,
        ),
        (
            &parent,
            &child,
            json!([{"fact": 1, "kind": "drifted", "note": "a\nb\nc"}]),
            code::INVALID_PARAMS,
        ),
        (
            &parent,
            &child,
            json!([held[0], {"fact": 9, "kind": "held"}]),
            code::INVALID_PARAMS,
        ),
        (&parent, &unpinned, held.clone(), code::INVALID_PARAMS),
        (&parent, &"999".to_owned(), held.clone(), code::NOT_FOUND),
        (&"someone".to_owned(), &child, held.clone(), code::FORBIDDEN),
    ];
    for (caller, agent, verdicts, expected) in cases {
        let err = check(&f, caller, agent, verdicts.clone())
            .await
            .unwrap_err();
        assert_eq!(err.code, expected, "{verdicts}: {}", err.message);
    }
    assert_eq!(checks(&f, &child).await, Value::Null);
}

#[tokio::test]
async fn a12554a_a_check_without_verdicts_names_the_field_and_the_pin_size() {
    let f = Fixture::running("sleep 30");
    let (parent, child) = pinned_child(&f).await;
    let ctx = rpc::Ctx {
        actor: contracts::Actor {
            kind: contracts::ActorKind::Agent,
            id: parent,
            parent: None,
        },
        ..f.ctx()
    };
    for params in [
        json!({"agent": child}),
        json!({"agent": child, "verdicts": []}),
    ] {
        let params = serde_json::from_value(params).unwrap();
        let err = f.agents.check_report(&ctx, params).unwrap_err();
        assert_eq!(err.code, code::INVALID_PARAMS);
        assert!(err.message.contains("verdicts"), "{}", err.message);
        assert!(err.message.contains("holds 3 facts"), "{}", err.message);
        assert!(
            err.message.contains(r#"{"fact":1,"kind":"held"}"#),
            "{}",
            err.message
        );
    }
    assert_eq!(checks(&f, &child).await, Value::Null);
}

async fn empty_check_message(f: &Fixture, facts: &[&str], params: Value) -> String {
    let parent = f.workstream("team", None).await;
    let child = spawn_by(
        f,
        &parent,
        json!({"order": full_order(), "pin": pin(facts, None)}),
    )
    .await
    .unwrap()
    .base
    .id;
    let ctx = rpc::Ctx {
        actor: contracts::Actor {
            kind: contracts::ActorKind::Agent,
            id: parent,
            parent: None,
        },
        ..f.ctx()
    };
    let mut params = params;
    params["agent"] = json!(child);
    let err = f
        .agents
        .check_report(&ctx, serde_json::from_value(params).unwrap())
        .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    assert_eq!(checks(f, &child).await, Value::Null);
    err.message
}

#[tokio::test]
async fn a12760a_an_empty_check_lists_every_fact_in_order() {
    let f = Fixture::running("sleep 30");
    let long = "x".repeat(100);
    let facts: Vec<String> = (1..=9)
        .map(|n| {
            if n == 2 {
                long.clone()
            } else {
                format!("fact {n}\nmore")
            }
        })
        .collect();
    let refs: Vec<&str> = facts.iter().map(String::as_str).collect();
    for params in [json!({}), json!({"verdicts": []})] {
        let message = empty_check_message(&f, &refs, params).await;
        let mut lines = message.lines();
        let head = lines.next().unwrap();
        assert!(head.contains("holds 9 facts") && head.contains(r#"{"fact":1,"kind":"held"}"#));
        let rest: Vec<&str> = lines.collect();
        assert_eq!(rest.len(), 9, "{message}");
        assert_eq!(rest[0], "1. fact 1…");
        assert_eq!(rest[1], format!("2. {}…", "x".repeat(80)));
        assert_eq!(rest[8], "9. fact 9…");
        assert!(!message.contains("more facts"));
    }
}

#[tokio::test]
async fn a12760a_a_long_pin_lists_the_facts_that_fit() {
    let f = Fixture::running("sleep 30");
    let facts: Vec<String> = (0..100).map(|n| format!("{n}{}", "y".repeat(70))).collect();
    let refs: Vec<&str> = facts.iter().map(String::as_str).collect();
    let message = empty_check_message(&f, &refs, json!({"verdicts": []})).await;
    let lines: Vec<&str> = message.lines().skip(1).collect();
    let (last, listed) = lines.split_last().unwrap();
    let k = 100 - listed.len();
    assert!(k > 0 && *last == format!("… and {k} more facts"), "{last}");
    assert!(listed.iter().map(|l| l.len() + 1).sum::<usize>() <= 2000);
    assert!(message.len() < 2500);
}

#[tokio::test]
async fn a8646e_an_out_of_range_call_names_every_number_and_the_size() {
    let f = Fixture::running("sleep 30");
    let (parent, child) = pinned_child(&f).await;
    let many = json!([
        {"fact": 1, "kind": "held"},
        {"fact": 6, "kind": "held"},
        {"fact": 4, "kind": "held"},
        {"fact": 5, "kind": "held"},
    ]);
    let err = check(&f, &parent, &child, many).await.unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    assert!(
        err.message
            .starts_with("pin facts 4, 5, 6 are outside 1 to 3; ")
            && err.message.ends_with("pin holds 3 facts"),
        "{}",
        err.message
    );
    let one = json!([{"fact": 4, "kind": "held"}]);
    let err = check(&f, &parent, &child, one).await.unwrap_err();
    assert!(
        err.message.starts_with("pin fact 4 is outside 1 to 3; "),
        "{}",
        err.message
    );
    assert_eq!(checks(&f, &child).await, Value::Null);
    let within = json!([{"fact": 3, "kind": "held"}]);
    check(&f, &parent, &child, within).await.unwrap();
}

#[tokio::test]
async fn a8646d_a_repeated_fact_is_refused_and_changes_nothing() {
    let f = Fixture::running("sleep 30");
    let (parent, child) = pinned_child(&f).await;
    let twice = json!([
        {"fact": 2, "kind": "drifted", "note": "x"},
        {"fact": 2, "kind": "held"},
    ]);
    let err = check(&f, &parent, &child, twice).await.unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    assert!(err.message.contains('2'), "{}", err.message);
    assert_eq!(checks(&f, &child).await, Value::Null);
    let distinct = json!([{"fact": 1, "kind": "held"}, {"fact": 2, "kind": "held"}]);
    check(&f, &parent, &child, distinct).await.unwrap();
}

#[tokio::test]
async fn a8646a_the_record_survives_reopen() {
    let f = Fixture::running("sleep 30");
    let (parent, child) = pinned_child(&f).await;
    let drifted = json!([{"fact": 2, "kind": "drifted", "note": "built it"}]);
    check(&f, &parent, &child, drifted.clone()).await.unwrap();
    let f = f.reopen();
    assert_eq!(checks(&f, &child).await, drifted);
}

#[tokio::test]
async fn a13457a_a_verdict_naming_its_fact_by_text_lists_the_numbered_facts() {
    let f = Fixture::running("sleep 30");
    let (parent, child) = pinned_child(&f).await;
    for fact in [json!("a"), json!(1.5), json!(-1), json!(null)] {
        let verdicts = json!([{"fact": fact, "kind": "held"}]);
        let err = check(&f, &parent, &child, verdicts).await.unwrap_err();
        assert_eq!(err.code, code::INVALID_PARAMS);
        for part in [
            "1 to 3",
            r#"{"fact":1,"kind":"held"}"#,
            "\n1. a\n2. b\n3. c",
        ] {
            assert!(err.message.contains(part), "{}", err.message);
        }
    }
    assert_eq!(checks(&f, &child).await, Value::Null);
}
