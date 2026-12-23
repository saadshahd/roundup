#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
use agents::placement::{AskPart, Destination, Placement, Request, place};
use async_trait::async_trait;
use std::sync::Mutex;

struct Answer(Vec<AskPart>);
#[async_trait]
impl Placement for Answer {
    async fn call(&self, _id: &str, _request: &Request) -> Result<Vec<AskPart>, String> {
        Ok(self.0.clone())
    }
}

#[tokio::test]
async fn a39_an_answer_that_is_not_a_checked_span_is_unclear() {
    let request = Request::new("fix café then ship".into(), vec![], vec![]);
    for (parts, cause) in [
        (
            vec![part(
                "repair café",
                Destination::New {
                    title: "Repair".into(),
                },
            )],
            "span",
        ),
        (
            vec![part(
                "fix café",
                Destination::Routed {
                    workstream: "gone".into(),
                },
            )],
            "unknown",
        ),
        (
            vec![part("fix café", Destination::New { title: "  ".into() })],
            "title",
        ),
        (
            vec![part(
                "",
                Destination::New {
                    title: "Repair".into(),
                },
            )],
            "empty",
        ),
        (
            vec![
                part(
                    "fix café",
                    Destination::New {
                        title: "Repair".into(),
                    },
                ),
                part(
                    "café",
                    Destination::New {
                        title: "Ship".into(),
                    },
                ),
            ],
            "overlap",
        ),
        (vec![], "empty"),
        (
            vec![part(
                "fix café",
                Destination::Unclear {
                    question: "Where?".into(),
                    candidates: vec!["x".into(); 4],
                },
            )],
            "three",
        ),
        (
            vec![part(
                "fix café",
                Destination::Unclear {
                    question: "Where?".into(),
                    candidates: vec!["gone".into()],
                },
            )],
            "unknown",
        ),
    ] {
        let logs = Mutex::new(vec![]);
        let result = place(&Answer(parts), "ask-39", &request, |id, cause| {
            logs.lock().unwrap().push((id.to_owned(), cause.to_owned()))
        })
        .await;
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].text, "fix café then ship");
        let Destination::Unclear {
            question,
            candidates,
        } = &result[0].destination
        else {
            panic!("{result:?}")
        };
        assert!(
            question.starts_with("Couldn't place this: ") && question.contains(cause),
            "{question}"
        );
        assert!(candidates.is_empty());
        let logs = logs.lock().unwrap();
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0].0, "ask-39");
        assert_eq!(question, &format!("Couldn't place this: {}", logs[0].1));
    }
}
fn part(text: &str, destination: Destination) -> AskPart {
    AskPart {
        project: None,
        text: text.into(),
        destination,
    }
}

#[tokio::test]
async fn a39_a_failed_or_slow_call_is_unclear_and_logged_once() {
    use agents::claude_code::Launcher;
    use std::{os::unix::fs::PermissionsExt, sync::Arc, time::Duration};
    for (body, cause) in [
        ("sys.exit(7)", "exit"),
        ("print('{}')", "structured output"),
        (
            r#"print('{"structured_output":{"parts":[{"text":"/skill 原文","kind":"routed"}]}}')"#,
            "structured output",
        ),
        ("pass", "structured output"),
        ("while True: pass", "timed out after 60 seconds"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("fault");
        let started = dir.path().join("started");
        std::fs::write(&bin, format!("#!/usr/bin/env python3\nimport os, sys\nsys.stdin.read()\nwith open({:?}, 'w') as f: f.write(str(os.getpid()))\nos.replace({:?}, {:?})\n{body}\n", started.with_extension("tmp").to_str().unwrap(), started.with_extension("tmp").to_str().unwrap(), started.to_str().unwrap())).unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        let call = Launcher::new(
            bin.to_str().unwrap(),
            dir.path().join("config"),
            dir.path().join("rup"),
            None,
        )
        .placement();
        let logs = Arc::new(Mutex::new(vec![]));
        let sink = logs.clone();
        let task = tokio::spawn(async move {
            place(
                &call,
                "ask-failed",
                &Request::new("/skill 原文".into(), vec![], vec![]),
                |id, cause| sink.lock().unwrap().push((id.to_owned(), cause.to_owned())),
            )
            .await
        });
        if cause.starts_with("timed") {
            tokio::time::timeout(Duration::from_secs(10), async {
                while !started.exists() {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap();
            tokio::time::pause();
            tokio::time::advance(Duration::from_secs(59)).await;
            assert!(!task.is_finished());
            tokio::time::advance(Duration::from_secs(1)).await;
        }
        let result = task.await.unwrap();
        if cause.starts_with("timed") {
            tokio::time::resume();
        }
        assert_eq!(
            result,
            vec![part(
                "/skill 原文",
                Destination::Unclear {
                    question: format!("Couldn't place this: {}", logs.lock().unwrap()[0].1),
                    candidates: vec![]
                }
            )]
        );
        let logs = logs.lock().unwrap();
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0].0, "ask-failed");
        assert!(logs[0].1.contains(cause), "{logs:?}");
        let pid: i32 = std::fs::read_to_string(started).unwrap().parse().unwrap();
        assert!(
            rustix::process::test_kill_process(rustix::process::Pid::from_raw(pid).unwrap())
                .is_err(),
            "call still running or unreaped"
        );
    }
}

#[tokio::test]
async fn a39_checked_parts_preserve_the_original_bytes() {
    let request = Request::new("café café /ship 原文".into(), vec![], vec![]);
    let parts = vec![
        part(
            "café",
            Destination::New {
                title: "Repair".into(),
            },
        ),
        part(
            "café",
            Destination::New {
                title: "More repair".into(),
            },
        ),
        part(
            "/ship 原文",
            Destination::Unclear {
                question: "Where?".into(),
                candidates: vec![],
            },
        ),
    ];
    assert_eq!(
        place(
            &Answer(parts.clone()),
            "accepted",
            &request,
            |_, cause| panic!("{cause}")
        )
        .await,
        parts
    );
}

#[test]
fn a39_input_holds_five_newest_asks_and_all_workstream_facts() {
    use agents::placement::EarlierAsk;
    use serde_json::json;
    let rail = rail();
    let earlier = (0..7)
        .map(|at| EarlierAsk {
            at,
            parts: vec![part(
                &format!("earlier {at}"),
                Destination::Routed {
                    workstream: "work".into(),
                },
            )],
        })
        .collect();
    let value = serde_json::to_value(Request::new("now".into(), earlier, rail)).unwrap();
    assert_eq!(
        value["earlier"]
            .as_array()
            .unwrap()
            .iter()
            .map(|ask| ask["at"].as_i64().unwrap())
            .collect::<Vec<_>>(),
        [6, 5, 4, 3, 2]
    );
    assert_eq!(
        value["earlier"][0]["parts"][0],
        json!({"text":"earlier 6", "kind":"routed", "workstream":"work"})
    );
    assert_eq!(
        value["workstreams"],
        json!([
            {"id":"work", "name":"Repair", "title":"Fix café", "ask":"Fix the coffee", "question":null, "status":"idle"},
            {"id":"question", "name":"Question", "title":null, "ask":null, "question":"Which ship?", "status":null}
        ])
    );
}

#[tokio::test]
async fn a39_repeated_text_can_use_a_later_nonoverlapping_span() {
    let request = Request::new("ababa".into(), vec![], vec![]);
    let parts = vec![
        part(
            "aba",
            Destination::New {
                title: "Long".into(),
            },
        ),
        part(
            "ab",
            Destination::New {
                title: "Short".into(),
            },
        ),
    ];
    assert_eq!(
        place(
            &Answer(parts.clone()),
            "repeated",
            &request,
            |_, cause| panic!("{cause}")
        )
        .await,
        parts
    );
}

fn rail() -> Vec<contracts::agent::RailNode> {
    use serde_json::json;
    [
        json!({"id":"work", "kind":"workstream", "name":"Repair", "parent":null, "order":0, "status":{"kind":"idle", "label":"idle", "since":0,"finished":"0"}, "attempt":null, "status_revision":null, "terminal_id":null, "worktree":null, "can_resume":false, "channel":null, "work":{"kind":"work", "title":"Fix café", "ask":"Fix the coffee", "limits":[]}, "stray":[], "model":null, "effort":null}),
        json!({"id":"question", "kind":"workstream", "name":"Question", "parent":null, "order":1, "status":null, "attempt":null, "status_revision":null, "terminal_id":null, "worktree":null, "can_resume":false, "channel":null, "work":{"kind":"clarification", "question":"Which ship?"}, "stray":[], "model":null, "effort":null}),
    ].into_iter().map(|node| serde_json::from_value(node).unwrap()).collect()
}

#[tokio::test]
async fn a39_known_workstreams_can_be_routed_or_candidates() {
    let request = Request::new("repair; question".into(), vec![], rail());
    let parts = vec![
        part(
            "repair",
            Destination::Routed {
                workstream: "work".into(),
            },
        ),
        part(
            "question",
            Destination::Unclear {
                question: "Which?".into(),
                candidates: vec!["work".into(), "question".into()],
            },
        ),
    ];
    assert_eq!(
        place(
            &Answer(parts.clone()),
            "known",
            &request,
            |_, cause| panic!("{cause}")
        )
        .await,
        parts
    );
}

#[test]
#[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
fn a39_unplaceable_repeated_spans_return_unclear_promptly() {
    let (sent, received) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let request = Request::new(
            format!("{}{}", "ab".repeat(12), "b".repeat(20)),
            vec![],
            vec![],
        );
        let parts = vec![
            part(
                "a",
                Destination::New {
                    title: "Repair".into()
                }
            );
            13
        ];
        let result = runtime.block_on(place(&Answer(parts), "repeated", &request, |_, _| {}));
        let _ = sent.send((request.text, result));
    });
    let (text, result) = received
        .recv_timeout(std::time::Duration::from_secs(2))
        .expect("unplaceable repeated spans must finish promptly");
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].text, text);
    assert!(
        matches!(&result[0].destination, Destination::Unclear { candidates, .. } if candidates.is_empty())
    );
}

#[test]
fn a3507c_placement_extends_settings_without_tools() {
    use agents::claude_code::{Launcher, MARKERS};
    use serde_json::{Value, json};
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("custom-config");
    let project = dir.path().join("project");
    let empty = dir.path().join("empty");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::create_dir_all(project.join(".claude")).unwrap();
    std::fs::create_dir(&empty).unwrap();
    std::fs::write(
        config.join("settings.json"),
        json!({
            "unknown":{"user":true}, "env":{"LAYER":"user", "ANTHROPIC_MODEL":"user-model", "CLAUDE_CODE_EFFORT_LEVEL":"user-effort"},
            "hooks":{"Stop":[{"hooks":[{"type":"command", "command":"user-hook"}]}]},
            "permissions":{"deny":["Read(secret)"]},
            "mcpServers":{"user":{"command":"must-not-run"}}
        })
        .to_string(),
    )
    .unwrap();
    std::fs::write(
        project.join(".claude/settings.json"),
        r#"{"env":{"LAYER":"project"},"unknown":{"project":true}}"#,
    )
    .unwrap();
    std::fs::write(
        project.join(".claude/settings.local.json"),
        r#"{"env":{"LAYER":"local"},"unknown":{"local":true}}"#,
    )
    .unwrap();
    let launcher = Launcher::new(
        "claude",
        config.join(".claude.json"),
        dir.path().join("rup"),
        None,
    );
    let (command, settings_file) = launcher
        .placement()
        .in_project(&project)
        .command(&empty)
        .unwrap();
    let command = command.as_std();
    assert_eq!(command.get_current_dir(), Some(empty.as_path()));
    let args: Vec<_> = command
        .get_args()
        .map(|arg| arg.to_str().unwrap())
        .collect();
    let after = |flag| args.windows(2).find(|pair| pair[0] == flag).unwrap()[1];
    assert_eq!(after("--tools"), "");
    assert_eq!(after("--model"), "haiku");
    assert_eq!(after("--effort"), "low");
    assert_eq!(after("--output-format"), "json");
    let schema: Value = serde_json::from_str(after("--json-schema")).unwrap();
    assert!(schema["properties"]["parts"]["items"]["anyOf"].is_array());
    for flag in [
        "--strict-mcp-config",
        "--disable-slash-commands",
        "--no-session-persistence",
    ] {
        assert!(args.contains(&flag));
    }
    assert!(!args.contains(&"--setting-sources"));
    assert!(!args.contains(&"--mcp-config"));
    assert_eq!(
        std::path::Path::new(after("--settings")),
        settings_file.path()
    );
    let settings: Value =
        serde_json::from_slice(&std::fs::read(settings_file.path()).unwrap()).unwrap();
    assert_eq!(
        settings["unknown"],
        json!({"user":true,"project":true,"local":true})
    );
    assert_eq!(settings["env"]["LAYER"], "local");
    assert_eq!(settings["env"]["ANTHROPIC_MODEL"], "haiku");
    assert_eq!(settings["env"]["CLAUDE_CODE_EFFORT_LEVEL"], "low");
    assert_eq!(
        settings["hooks"]["Stop"][0]["hooks"][0]["command"],
        "user-hook"
    );
    assert_eq!(settings["permissions"]["deny"], json!(["Read(secret)"]));
    let removed: Vec<_> = command
        .get_envs()
        .filter_map(|(key, value)| value.is_none().then_some(key.to_str().unwrap()))
        .collect();
    assert_eq!(removed.len(), MARKERS.len());
    for marker in MARKERS {
        assert!(removed.contains(&marker));
    }
    assert_eq!(std::fs::read_dir(empty).unwrap().count(), 0);
}

fn stream(id: &str, name: &str) -> contracts::agent::RailNode {
    serde_json::from_value(serde_json::json!({
        "id": id, "kind": "workstream", "name": name, "parent": null, "order": 0,
        "status": null, "attempt": null, "status_revision": null,
        "terminal_id": null, "worktree": null, "can_resume": false, "channel": null, "work": null, "stray": [], "model": null, "effort": null
    }))
    .expect("a Workstream node")
}

fn request_streams(request: &Request) -> Vec<(Option<String>, String)> {
    serde_json::to_value(request).unwrap()["workstreams"]
        .as_array()
        .unwrap()
        .iter()
        .map(|each| {
            (
                each["project"].as_str().map(str::to_owned),
                each["id"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn u6271a_a_request_holds_every_open_projects_workstreams() {
    let request = Request::across(
        "ship the docs".into(),
        vec![],
        vec![
            (Some("alpha".into()), vec![stream("w1", "Build")]),
            (Some("beta".into()), vec![stream("w2", "Docs")]),
        ],
        None,
    );
    assert_eq!(
        request_streams(&request),
        [
            (Some("alpha".into()), "w1".into()),
            (Some("beta".into()), "w2".into())
        ]
    );
}

#[test]
fn u6271a_a_fixed_project_narrows_the_request() {
    let request = Request::across(
        "ship the docs".into(),
        vec![],
        vec![
            (Some("alpha".into()), vec![stream("w1", "Build")]),
            (Some("beta".into()), vec![stream("w2", "Docs")]),
        ],
        Some("beta"),
    );
    assert_eq!(
        request_streams(&request),
        [(Some("beta".into()), "w2".into())]
    );
}

fn two_projects() -> Request {
    Request::across(
        "ship the docs".into(),
        vec![],
        vec![
            (Some("alpha".into()), vec![stream("w1", "Build")]),
            (Some("beta".into()), vec![stream("w2", "Docs")]),
        ],
        None,
    )
}

struct Fixed(Vec<AskPart>);
#[async_trait::async_trait]
impl agents::placement::Placement for Fixed {
    async fn call(&self, _: &str, _: &Request) -> Result<Vec<AskPart>, String> {
        Ok(self.0.clone())
    }
}

#[tokio::test]
async fn u6271a_an_unclear_project_asks_back() {
    let request = two_projects();
    let new = |project: Option<&str>| {
        let mut each = part(
            "ship the docs",
            Destination::New {
                title: "Docs".into(),
            },
        );
        each.project = project.map(str::to_owned);
        each
    };
    for (answer, placed) in [
        (new(Some("beta")), true),
        (new(None), false),
        (new(Some("gamma")), false),
    ] {
        let parts = agents::placement::place(&Fixed(vec![answer]), "a", &request, |_, _| {}).await;
        assert_eq!(
            matches!(parts[0].destination, Destination::New { .. }),
            placed
        );
        assert_eq!(
            matches!(parts[0].destination, Destination::Unclear { .. }),
            !placed
        );
    }
}

mod a10181 {
    use super::*;
    use agents::claude_code::{Decider, Launcher, Point, Provider, Toggles};
    use serde_json::{Value, json};
    use std::{os::unix::fs::PermissionsExt, sync::Arc, time::Duration};

    struct Fake {
        answer: Result<Value, String>,
        seen: Mutex<Vec<(Point, Value)>>,
    }

    #[async_trait]
    impl Provider for Fake {
        async fn answer(
            &self,
            point: Point,
            _: &str,
            _: &str,
            input: &[u8],
            _: Duration,
        ) -> Result<Value, String> {
            self.seen
                .lock()
                .unwrap()
                .push((point, serde_json::from_slice(input).unwrap()));
            self.answer.clone()
        }
    }

    fn fake(answer: Result<Value, String>) -> Arc<Fake> {
        Arc::new(Fake {
            answer,
            seen: Mutex::new(vec![]),
        })
    }

    fn call(
        dir: &std::path::Path,
        fake: &Arc<Fake>,
        toggles: Toggles,
    ) -> agents::claude_code::PlacementCall {
        let bin = dir.join("claude");
        std::fs::write(
            &bin,
            "#!/bin/sh\ncat >/dev/null\nprintf '{\"structured_output\":{\"parts\":[{\"kind\":\"new\",\"title\":\"Rules\",\"text\":\"one\"}]}}'\n",
        )
        .unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        Launcher::new(
            bin.to_str().unwrap(),
            dir.join("config"),
            dir.join("rup"),
            None,
        )
        .placement()
        .with_decider(Decider::default().with_provider(
            fake.clone(),
            toggles,
            dir.join("decide.log"),
        ))
    }

    fn on() -> Toggles {
        Toggles {
            placement: true,
            ..Toggles::default()
        }
    }

    fn request(text: &str) -> Request {
        Request::new(
            text.into(),
            vec![],
            vec![stream("a", "Alpha"), stream("b", "Beta")],
        )
    }

    async fn placed(answer: Value, text: &str) -> Vec<AskPart> {
        let dir = tempfile::tempdir().unwrap();
        let fake = fake(Ok(answer));
        place(
            &call(dir.path(), &fake, on()),
            "id",
            &request(text),
            |_, _| {},
        )
        .await
    }

    #[tokio::test]
    async fn a10181a_a_placement_sends_one_decide_request_with_a_choice_per_span() {
        let dir = tempfile::tempdir().unwrap();
        let fake = fake(Ok(json!({"answers": []})));
        let text = "fix the build\nnow\n\nwrite docs";
        place(
            &call(dir.path(), &fake, on()),
            "id",
            &request(text),
            |_, _| {},
        )
        .await;
        let seen = fake.seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        let questions = seen[0].1["questions"].as_array().unwrap();
        assert_eq!(questions.len(), 2);
        assert_eq!(questions[0]["text"], "fix the build\nnow");
        for question in questions {
            let options = question["choice"].as_array().unwrap();
            assert_eq!(options.len(), 2);
            assert_eq!(options[0]["n"], 1);
            assert_eq!(options[1]["id"], "b");
        }
        assert!(!seen[0].1.to_string().contains("earlier"));
    }

    #[test]
    fn a10181a_the_spans_are_checked_slices_split_by_code() {
        let held = request("one\ntwo\n\n\nthree  \n");
        let spans = held.spans();
        assert_eq!(spans, vec!["one\ntwo", "three  "]);
        let many = "a\n\nb\n\nc\n\nd\n\ne\n\nf";
        assert_eq!(request(many).spans(), vec![many]);
        assert_eq!(request("   ").spans(), vec!["   "]);
    }

    #[tokio::test]
    async fn a10181a_a_token_rule_asks_no_provider() {
        let dir = tempfile::tempdir().unwrap();
        let fake = fake(Ok(json!({"answers": []})));
        let _ = call(dir.path(), &fake, Toggles::default())
            .call("id", &request("x"))
            .await;
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a10181b_a_confident_fit_routes_to_the_picked_workstream() {
        let parts = placed(
            json!({"answers": [{"id": "span0", "confidence": 0.9, "probabilities": [0.05, 0.9]}]}),
            "fix it",
        )
        .await;
        assert_eq!(
            parts,
            vec![part(
                "fix it",
                Destination::Routed {
                    workstream: "b".into()
                }
            )]
        );
    }

    #[tokio::test]
    async fn a10181b_a_confident_no_fit_is_new() {
        let parts = placed(
            json!({"answers": [{"id": "span0", "confidence": 0.1, "probabilities": [0.5, 0.5]}]}),
            "one two three four five six seven",
        )
        .await;
        assert_eq!(
            parts,
            vec![part(
                "one two three four five six seven",
                Destination::New {
                    title: "one two three four five six".into()
                }
            )]
        );
    }

    #[tokio::test]
    async fn a10181b_a_middle_band_or_failed_answer_is_unclear() {
        for answer in [
            json!({"answers": [{"id": "span0", "confidence": 0.5, "probabilities": [0.0, 0.9]}]}),
            json!({"answers": [{"id": "span0", "confidence": 0.9, "probabilities": [0.5, 0.5]}]}),
            json!({"answers": []}),
            json!({"nope": 1}),
        ] {
            let parts = placed(answer, "fix it").await;
            assert!(matches!(
                parts.as_slice(),
                [AskPart { text, destination: Destination::Unclear { candidates, .. }, .. }]
                    if text == "fix it" && candidates.is_empty()
            ));
        }
        let dir = tempfile::tempdir().unwrap();
        let down = fake(Err("down".into()));
        let parts = place(
            &call(dir.path(), &down, on()),
            "id",
            &request("fix it"),
            |_, _| {},
        )
        .await;
        assert!(matches!(
            parts.as_slice(),
            [AskPart {
                destination: Destination::Unclear { .. },
                ..
            }]
        ));
    }

    struct Hang;

    #[async_trait]
    impl Provider for Hang {
        async fn answer(
            &self,
            _: Point,
            _: &str,
            _: &str,
            _: &[u8],
            _: Duration,
        ) -> Result<Value, String> {
            std::future::pending().await
        }
    }

    fn each_unclear(parts: &[AskPart]) {
        let texts: Vec<_> = parts.iter().map(|part| part.text.as_str()).collect();
        assert_eq!(texts, ["one", "two", "three"]);
        for part in parts {
            assert!(matches!(
                &part.destination,
                Destination::Unclear { candidates, .. } if candidates.is_empty()
            ));
        }
    }

    #[tokio::test]
    async fn a10181d_a_provider_error_makes_one_unclear_part_per_span() {
        let dir = tempfile::tempdir().unwrap();
        let down = fake(Err("down".into()));
        let parts = place(
            &call(dir.path(), &down, on()),
            "id",
            &request("one\n\ntwo\n\nthree"),
            |_, _| {},
        )
        .await;
        each_unclear(&parts);
    }

    #[tokio::test(start_paused = true)]
    async fn a10181d_a_provider_timeout_makes_one_unclear_part_per_span() {
        let dir = tempfile::tempdir().unwrap();
        let placement = call(dir.path(), &fake(Ok(json!({}))), on()).with_decider(
            Decider::default().with_provider(Arc::new(Hang), on(), dir.path().join("decide.log")),
        );
        let parts = place(&placement, "id", &request("one\n\ntwo\n\nthree"), |_, _| {}).await;
        each_unclear(&parts);
    }

    #[tokio::test]
    async fn a10181b_a_pick_outside_the_choice_is_unclear() {
        let parts = placed(
            json!({"answers": [{"id": "span0", "confidence": 0.9, "probabilities": [0.0, 0.0, 0.9]}]}),
            "fix it",
        )
        .await;
        assert!(matches!(
            parts.as_slice(),
            [AskPart {
                destination: Destination::Unclear { .. },
                ..
            }]
        ));
    }

    #[tokio::test]
    async fn a10181c_shadow_mode_logs_both_and_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let fake = fake(Ok(
            json!({"answers": [{"id": "span0", "confidence": 0.9, "probabilities": [0.9, 0.0]}]}),
        ));
        let shadow = Toggles {
            placement_shadow: true,
            ..Toggles::default()
        };
        let parts = place(
            &call(dir.path(), &fake, shadow),
            "id",
            &request("one"),
            |_, _| {},
        )
        .await;
        assert_eq!(
            parts,
            vec![part(
                "one",
                Destination::New {
                    title: "Rules".into()
                }
            )]
        );
        assert_eq!(fake.seen.lock().unwrap().len(), 1);
        let log = std::fs::read_to_string(dir.path().join("decide.log")).unwrap();
        assert_eq!(log.lines().count(), 1);
        assert!(
            log.contains("placement") && log.contains("Rules") && log.contains("probabilities")
        );
    }

    #[tokio::test]
    async fn a10181c_a_toggle_off_leaves_a39_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let fake = fake(Ok(json!({"answers": []})));
        let parts = place(
            &call(dir.path(), &fake, Toggles::default()),
            "id",
            &request("one"),
            |_, _| {},
        )
        .await;
        assert_eq!(
            parts,
            vec![part(
                "one",
                Destination::New {
                    title: "Rules".into()
                }
            )]
        );
        assert!(fake.seen.lock().unwrap().is_empty());
        assert!(!dir.path().join("decide.log").exists());
    }
}

#[tokio::test]
async fn o21_a_new_destination_title_is_cut_not_refused() {
    let request = Request::new("fix café".into(), vec![], vec![]);
    let long = part(
        "fix café",
        Destination::New {
            title: " one two  three four five six seven ".into(),
        },
    );
    let placed = place(&Answer(vec![long]), "accepted", &request, |_, cause| {
        panic!("{cause}")
    })
    .await;
    assert_eq!(
        placed,
        vec![part(
            "fix café",
            Destination::New {
                title: "one two three four five six".into()
            }
        )]
    );
}
