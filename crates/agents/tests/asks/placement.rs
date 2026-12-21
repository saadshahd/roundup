use super::*;

#[tokio::test]
async fn a40_send_returns_at_once_and_the_parts_follow() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::open(dir.path());
    let ask = tokio::time::timeout(Duration::from_secs(1), h.send("keep my words"))
        .await
        .unwrap();
    assert_eq!(ask["parts"][0]["state"], "placing");
    assert_eq!(h.list().await[0], ask);
    let call = h.calls.recv().await.unwrap();
    assert_eq!(
        serde_json::to_value(&call.request).unwrap()["text"],
        "keep my words"
    );
    let mut events = h.ctx.bus.subscribe();
    call.answer
        .send(vec![AskPart {
            project: None,
            text: "keep my words".into(),
            destination: Destination::Unclear {
                question: "Which work?".into(),
                candidates: vec![],
            },
        }])
        .unwrap();
    let changed = tokio::time::timeout(Duration::from_secs(1), events.recv())
        .await
        .unwrap()
        .unwrap();
    let wire = serde_json::to_value(changed).unwrap();
    assert_eq!(wire["name"], "ask.changed");
    assert_eq!(wire["data"]["ask"]["parts"][0]["state"], "waiting");
    assert_eq!(
        h.list().await[0]["parts"][0]["placement"]["question"],
        "Which work?"
    );
}

#[tokio::test]
async fn a40_a_two_topic_message_becomes_two_parts() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::open(dir.path());
    let mut events = h.ctx.bus.subscribe();
    h.send("fix café; ship 🚀").await;
    let call = h.calls.recv().await.unwrap();
    call.answer
        .send(
            ["fix café", "ship 🚀"]
                .map(|text| AskPart {
                    project: None,
                    text: text.into(),
                    destination: Destination::Unclear {
                        question: "Where?".into(),
                        candidates: vec![],
                    },
                })
                .to_vec(),
        )
        .unwrap();
    loop {
        let wire = serde_json::to_value(
            tokio::time::timeout(Duration::from_secs(1), events.recv())
                .await
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        if wire["data"]["ask"]["parts"]
            .as_array()
            .is_some_and(|parts| parts.len() == 2)
        {
            assert_eq!(wire["data"]["ask"]["parts"][0]["text"], "fix café");
            assert_eq!(wire["data"]["ask"]["parts"][1]["text"], "ship 🚀");
            break;
        }
    }
    assert_eq!(h.count.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a40_naming_a_workstream_makes_no_call() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::open(dir.path());
    let mut events = h.ctx.bus.subscribe();
    h.send("@missing /skill café\n x").await;
    loop {
        let wire = serde_json::to_value(
            tokio::time::timeout(Duration::from_secs(1), events.recv())
                .await
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        if wire["data"]["ask"]["parts"][0]["state"] == "waiting" {
            assert_eq!(wire["data"]["ask"]["parts"][0]["text"], "/skill café\n x");
            assert_eq!(
                wire["data"]["ask"]["parts"][0]["placement"]["question"],
                "No Workstream is named missing"
            );
            break;
        }
    }
    assert_eq!(h.count.load(Ordering::SeqCst), 0);
    assert_eq!(
        h.agents
            .call(&h.ctx, "rail.tree", Value::Null)
            .await
            .unwrap(),
        json!([])
    );
}

#[tokio::test]
async fn a40_bounds_store_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::open(dir.path());
    for text in [" \n\t".to_string(), "é".repeat(16_385)] {
        let err = h
            .asks
            .call(&h.ctx, "ask.send", json!({"text":text}))
            .await
            .unwrap_err();
        assert_eq!(err.code, code::INVALID_PARAMS);
    }
    assert_eq!(h.list().await, json!([]));
    assert_eq!(h.count.load(Ordering::SeqCst), 0);
}

#[test]
fn a40_asks_survive_a_restart_and_placing_becomes_unclear() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    };
    let id = runtime().block_on(async {
        let mut h = Harness::open(dir.path());
        h.waiting("first").await;
        h.send("second").await["id"].clone()
    });
    runtime().block_on(async {
        let h = Harness::open(dir.path());
        let asks = h.list().await;
        assert_eq!(asks.as_array().unwrap().len(), 2);
        assert_eq!(asks[0]["id"], id);
        assert_eq!(
            asks[0]["parts"][0]["placement"]["question"],
            "roundup restarted before placing this"
        );
        assert_eq!(asks[0]["parts"][0]["state"], "waiting");
        assert_eq!(asks[1]["text"], "first");
        assert_eq!(h.count.load(Ordering::SeqCst), 0);
    });
}

#[tokio::test]
async fn a40_an_agent_cannot_call_the_ask_methods() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::open(dir.path());
    h.ctx.actor = Actor {
        kind: ActorKind::Agent,
        id: "door".into(),
        parent: None,
    };
    for method in ["ask.send", "ask.list", "ask.pick"] {
        assert_eq!(
            h.asks
                .call(&h.ctx, method, json!({}))
                .await
                .unwrap_err()
                .code,
            code::FORBIDDEN
        );
    }
    assert_eq!(h.count.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a42_a_pick_can_drop_without_usage_and_cannot_repeat() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::open(dir.path());
    let ask = h.waiting("/skill x").await;
    let picked = h
        .asks
        .call(
            &h.ctx,
            "ask.pick",
            json!({"id":ask["id"],"part":0,"target":{"kind":"drop"}}),
        )
        .await
        .unwrap();
    assert_eq!(picked["parts"][0]["state"], "dropped");
    assert_eq!(
        h.asks
            .call(
                &h.ctx,
                "ask.pick",
                json!({"id":ask["id"],"part":0,"target":{"kind":"drop"}})
            )
            .await
            .unwrap_err()
            .code,
        code::CONFLICT
    );
    assert_eq!(h.count.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a42_an_invalid_pick_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::open(dir.path());
    let ask = h.waiting("work").await;
    for target in [json!({"kind":"workstream","id":"missing"})] {
        assert_eq!(
            h.asks
                .call(
                    &h.ctx,
                    "ask.pick",
                    json!({"id":ask["id"],"part":0,"target":target})
                )
                .await
                .unwrap_err()
                .code,
            code::INVALID_PARAMS
        );
        assert_eq!(h.list().await[0], ask);
    }
    assert_eq!(h.count.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a40_an_ambiguous_name_waits_without_a_call() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::open(dir.path());
    for _ in 0..2 {
        h.agents
            .call(&h.ctx, "rail.createWorkstream", json!({"name":"Same"}))
            .await
            .unwrap();
    }
    let mut events = h.ctx.bus.subscribe();
    let ask = h.send("@same words").await;
    loop {
        let wire = serde_json::to_value(
            tokio::time::timeout(Duration::from_secs(2), events.recv())
                .await
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        if wire["data"]["ask"]["id"] == ask["id"]
            && wire["data"]["ask"]["parts"][0]["state"] == "waiting"
        {
            assert_eq!(
                wire["data"]["ask"]["parts"][0]["placement"]["question"],
                "2 Workstreams are named same"
            );
            assert_eq!(
                wire["data"]["ask"]["parts"][0]["placement"]["candidates"]
                    .as_array()
                    .unwrap()
                    .len(),
                2
            );
            break;
        }
    }
    assert_eq!(h.count.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn u6271a_place_is_a_pure_call_that_names_each_parts_project() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::open(dir.path());
    let projects = json!([{"name":"alpha","tree":[]},{"name":"beta","tree":[]}]);
    let (placed, call) = tokio::join!(
        h.asks.call(
            &h.ctx,
            "ask.place",
            json!({"text":"ship the docs","projects":projects,"project":"beta"})
        ),
        async {
            let call = h.calls.recv().await.unwrap();
            let wire = serde_json::to_value(&call.request).unwrap();
            call.answer
                .send(vec![AskPart {
                    project: None,
                    text: "ship the docs".into(),
                    destination: Destination::New {
                        title: "Docs".into(),
                    },
                }])
                .unwrap();
            wire
        }
    );
    assert_eq!(call["projects"], json!(["beta"]));
    let placed = placed.unwrap();
    assert_eq!(placed[0]["placement"]["project"], "beta");
    assert_eq!(placed[0]["placement"]["title"], "Docs");
    assert_eq!(h.list().await, json!([]));
}

#[tokio::test]
async fn u6271a_send_stores_placed_parts_without_a_second_call() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::open(dir.path());
    let ask = h
        .asks
        .call(
            &h.ctx,
            "ask.send",
            json!({"text":"one; two","parts":[
                {"text":"one","placement":{"kind":"unclear","question":"Which?","candidates":[]}},
                {"text":"two","placement":{"kind":"unclear","question":"Which?","candidates":[]}}
            ]}),
        )
        .await
        .unwrap();
    assert_eq!(ask["parts"][1]["text"], "two");
    assert_eq!(ask["parts"][1]["state"], "waiting");
    assert_eq!(h.count.load(Ordering::SeqCst), 0);
}

async fn tree_with(h: &Harness, name: &str) -> Value {
    h.agents
        .call(&h.ctx, "rail.createWorkstream", json!({"name":name}))
        .await
        .unwrap();
    h.agents
        .call(&h.ctx, "rail.tree", Value::Null)
        .await
        .unwrap()
}

async fn placed(events: &mut rpc::Live, id: &Value) -> Value {
    loop {
        let event = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        if let contracts::EventData::AskChanged { ask } = event.data {
            let ask = serde_json::to_value(ask).unwrap();
            if ask["id"] == *id && ask["parts"][0]["state"] != "placing" {
                return ask;
            }
        }
    }
}

async fn sent(h: &Harness, text: &str, projects: Value) -> Value {
    let mut events = h.ctx.bus.subscribe();
    let ask = h
        .asks
        .call(&h.ctx, "ask.send", json!({"text":text,"projects":projects}))
        .await
        .unwrap();

    placed(&mut events, &ask["id"]).await
}

#[tokio::test]
async fn u8045d_a_mid_text_at_name_makes_no_call() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::open(dir.path());
    let tree = tree_with(&h, "Loop").await;
    let projects = json!([{"name":"Education","tree":tree},{"name":"Work","tree":[]}]);
    let ask = sent(&h, "tell @loop to stop", projects).await;
    assert_eq!(ask["parts"][0]["text"], "tell @loop to stop");
    assert_eq!(ask["parts"][0]["placement"]["kind"], "routed");
    assert_eq!(ask["parts"][0]["placement"]["project"], "Education");
    assert_eq!(h.count.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn u8045d_an_unknown_mid_text_at_name_asks_back() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::open(dir.path());
    let tree = tree_with(&h, "Loop").await;
    let projects = json!([{"name":"Education","tree":tree},{"name":"Work","tree":[]}]);
    let ask = sent(&h, "tell @nobody to stop", projects.clone()).await;
    assert_eq!(ask["parts"][0]["state"], "waiting");
    assert_eq!(
        ask["parts"][0]["placement"]["question"],
        "No Workstream is named nobody"
    );
    let ask = sent(&h, "#Work tell @loop to stop", projects).await;
    assert_eq!(ask["parts"][0]["state"], "waiting");
    assert_eq!(h.count.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn u8045d_an_unmatched_at_token_beside_a_match_asks_back() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::open(dir.path());
    let tree = tree_with(&h, "auth").await;
    let projects = json!([{"name":"Education","tree":tree},{"name":"Work","tree":[]}]);
    let ask = sent(&h, "fix @auth and @nosuch", projects).await;
    assert_eq!(ask["parts"][0]["state"], "waiting");
    assert_eq!(
        ask["parts"][0]["placement"]["question"],
        "No Workstream is named nosuch"
    );
    assert_eq!(h.count.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn u8045d_two_at_workstreams_offer_only_those_to_placement() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::open(dir.path());
    tree_with(&h, "Loop").await;
    tree_with(&h, "Docs").await;
    let tree = tree_with(&h, "Other").await;
    let projects = json!([{"name":"Education","tree":tree},{"name":"Work","tree":[]}]);
    let (_, call) = tokio::join!(
        h.asks.call(
            &h.ctx,
            "ask.send",
            json!({"text":"ask @loop and @docs","projects":projects})
        ),
        async {
            let call = h.calls.recv().await.unwrap();
            let wire = serde_json::to_value(&call.request).unwrap();
            call.answer.send(vec![]).unwrap();
            wire
        }
    );
    let mut names: Vec<_> = call["workstreams"]
        .as_array()
        .unwrap()
        .iter()
        .map(|each| each["name"].as_str().unwrap().to_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["Docs", "Loop"]);
}

#[tokio::test]
async fn u8045d_hash_and_at_together_route_with_no_call() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::open(dir.path());
    let tree = tree_with(&h, "Loop").await;
    let projects = json!([{"name":"Education","tree":tree},{"name":"Work","tree":[]}]);
    let ask = sent(&h, "#education fix it, tell @Loop", projects).await;
    assert_eq!(ask["parts"][0]["placement"]["kind"], "routed");
    assert_eq!(h.count.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn u8045c_one_hash_project_fixes_every_part() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::open(dir.path());
    let tree = tree_with(&h, "Loop").await;
    let projects = json!([{"name":"Education","tree":tree},{"name":"Work","tree":[]}]);
    let mut events = h.ctx.bus.subscribe();
    let (ask, call) = tokio::join!(
        h.asks.call(
            &h.ctx,
            "ask.send",
            json!({"text":"ship #Work docs","projects":projects})
        ),
        async {
            let call = h.calls.recv().await.unwrap();
            let wire = serde_json::to_value(&call.request).unwrap();
            call.answer
                .send(vec![AskPart {
                    project: None,
                    text: "ship #Work docs".into(),
                    destination: Destination::New {
                        title: "Docs".into(),
                    },
                }])
                .unwrap();
            wire
        }
    );
    assert_eq!(call["projects"], json!(["Work"]));
    assert_eq!(call["workstreams"], json!([]));
    let ask = placed(&mut events, &ask.unwrap()["id"]).await;
    assert_eq!(ask["parts"][0]["placement"]["project"], "Work");
}

#[tokio::test]
async fn u8045c_two_hash_projects_each_part_takes_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::open(dir.path());
    let projects = json!([{"name":"Education","tree":[]},{"name":"Work","tree":[]}]);
    let part = |text: &str| AskPart {
        project: None,
        text: text.into(),
        destination: Destination::New { title: text.into() },
    };
    let mut events = h.ctx.bus.subscribe();
    let (ask, _) = tokio::join!(
        h.asks.call(
            &h.ctx,
            "ask.send",
            json!({"text":"#Education a b #work c","projects":projects})
        ),
        async {
            let call = h.calls.recv().await.unwrap();
            call.answer
                .send(vec![part("#Education a"), part("b #work"), part("c")])
                .unwrap();
        }
    );
    let ask = placed(&mut events, &ask.unwrap()["id"]).await;
    let projects: Vec<_> = (0..3)
        .map(|i| ask["parts"][i]["placement"]["project"].clone())
        .collect();
    assert_eq!(
        projects,
        [json!("Education"), json!("Work"), json!("Education")]
    );
}

struct Echo(Arc<std::sync::Mutex<Vec<(String, String)>>>);

#[async_trait]
impl agents::ExtensionModes for Echo {
    fn modes(&self) -> Vec<(String, String)> {
        vec![("ext:echo".into(), "echo".into())]
    }
    async fn deliver(&self, mode: &str, text: &str, _item: Option<&str>) -> Result<(), String> {
        self.0.lock().unwrap().push((mode.into(), text.into()));
        Ok(())
    }
}

#[tokio::test]
async fn ep19_a_second_at_token_places_a_part_on_the_mode_and_delivers_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::open(dir.path());
    let tree = tree_with(&h, "Loop").await;
    let delivered = Arc::default();
    h.asks
        .extension_slot()
        .bind(Arc::new(Echo(Arc::clone(&delivered))));
    let mut events = h.ctx.bus.subscribe();
    let text = "@echo @loop fix it";
    let (ask, _) = tokio::join!(
        agents::with_attestation(
            true,
            h.asks.call(
                &h.ctx,
                "ask.send",
                json!({"text":text,"projects":[{"name":"P","tree":tree}]}),
            ),
        ),
        async {
            let call = h.calls.recv().await.unwrap();
            let wire = serde_json::to_value(&call.request).unwrap();
            assert_eq!(wire["modes"], json!([{"id":"ext:echo","name":"echo"}]));
            call.answer
                .send(vec![
                    AskPart::new(
                        "@echo",
                        Destination::Extension {
                            extension: "ext:echo".into(),
                        },
                    ),
                    AskPart::new(
                        " @loop fix it",
                        Destination::New {
                            title: "Fix".into(),
                        },
                    ),
                ])
                .unwrap();
        }
    );
    let ask = ask.unwrap();
    let ask = placed(&mut events, &ask["id"]).await;
    assert_eq!(ask["parts"][0]["placement"]["kind"], "extension");
    assert_eq!(ask["parts"][0]["state"], "typed");
    assert_eq!(delivered.lock().unwrap().len(), 1);
}

#[derive(Default)]
struct Asked {
    answered: std::sync::Mutex<Vec<(String, String)>>,
    delivered: std::sync::Mutex<Vec<String>>,
}

#[async_trait]
impl agents::ExtensionModes for Asked {
    fn modes(&self) -> Vec<(String, String)> {
        vec![("ext:echo".into(), "echo".into())]
    }
    async fn deliver(&self, _mode: &str, text: &str, _item: Option<&str>) -> Result<(), String> {
        self.delivered.lock().unwrap().push(text.into());
        Ok(())
    }
    async fn answer_open(&self, mode: &str, todo: &str, text: &str) -> Result<bool, String> {
        if (mode, todo) != ("ext:echo", "7") {
            return Ok(false);
        }
        self.answered
            .lock()
            .unwrap()
            .push((todo.into(), text.into()));
        Ok(true)
    }
}

async fn send_lone(h: &Harness, host: &Arc<Asked>, attested: bool, text: &str) -> Value {
    h.asks.extension_slot().bind(host.clone());
    let mut events = h.ctx.bus.subscribe();
    let ask = agents::with_attestation(
        attested,
        h.asks.call(&h.ctx, "ask.send", json!({"text": text})),
    )
    .await
    .unwrap();
    placed(&mut events, &ask["id"]).await["parts"][0].clone()
}

#[tokio::test]
async fn hu7_an_ask_naming_the_todo_answers_its_open_question() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::open(dir.path());
    let host = Arc::new(Asked::default());
    let part = send_lone(&h, &host, true, "@echo #7 use the second plan").await;
    assert_eq!(part["state"], "typed", "{part}");
    assert_eq!(
        *host.answered.lock().unwrap(),
        [("7".to_owned(), "use the second plan".to_owned())]
    );
    assert!(host.delivered.lock().unwrap().is_empty());
    let part = send_lone(&h, &host, true, "@echo #8 use the second plan").await;
    assert_eq!(part["state"], "typed", "{part}");
    assert_eq!(host.answered.lock().unwrap().len(), 1);
    assert_eq!(host.delivered.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn hu7_an_unattested_ask_answers_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::open(dir.path());
    let host = Arc::new(Asked::default());
    let part = send_lone(&h, &host, false, "@echo #7 use the second plan").await;
    assert_eq!(part["state"], "failed", "{part}");
    assert!(host.answered.lock().unwrap().is_empty());
    assert!(host.delivered.lock().unwrap().is_empty());
}

#[tokio::test]
async fn o21_a_place_new_title_is_cut_to_six_words() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::open(dir.path());
    let ask = h
        .asks
        .call(
            &h.ctx,
            "ask.send",
            json!({"text":"ship it","parts":[
                {"text":"ship it","placement":{"kind":"new","title":"one two three four five six seven"}}
            ]}),
        )
        .await
        .unwrap();
    assert_eq!(
        ask["parts"][0]["placement"]["title"],
        "one two three four five six"
    );
}

#[tokio::test]
async fn o21_a_long_ask_is_still_refused_in_every_caller_placed() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::open(dir.path());
    let text = "x".repeat(212);
    let err = h
        .asks
        .call(
            &h.ctx,
            "ask.send",
            json!({"text":text,"parts":[
                {"text":text,"placement":{"kind":"new","title":"one two three four five six seven"}}
            ]}),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, rpc::code::INVALID_PARAMS);
    assert!(!err.message.contains("title"), "{}", err.message);
}
