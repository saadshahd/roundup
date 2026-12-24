#![allow(clippy::disallowed_methods)]
use super::*;

async fn call_as(daemon: &Daemon, actor: Actor, params: Value) -> Result<Value, RpcError> {
    let (events, _) = mpsc::unbounded_channel();
    let mut conn = Conn {
        attested: false,
        settings_granted: false,
        guest: None,
        actor,
        peer: None,
        peer_key: None,
        events,
        output: None,
    };
    daemon.route_inner(&mut conn, "search.find", params).await
}

async fn find(daemon: &Daemon, query: &str) -> Value {
    call_as(daemon, Actor::user(), json!({ "query": query }))
        .await
        .unwrap()
}

fn ids(found: &Value, kind: &str) -> Vec<String> {
    found["hits"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|hit| hit["kind"] == kind)
        .map(|hit| hit["id"].as_str().unwrap().to_string())
        .collect()
}

fn say(dir: &Path, from: &str, to: &str, body: &str) {
    let db = storage::connect(dir).unwrap();
    db.execute(
        "INSERT INTO messages(from_actor,to_id,kind,body,status,at) VALUES (?1,?2,'note',?3,'delivered',5)",
        rusqlite::params![
            serde_json::to_string(&Actor { kind: contracts::ActorKind::Agent, id: from.into(), parent: None }).unwrap(),
            to,
            body
        ],
    )
    .unwrap();
}

async fn seeded(dir: &Path) -> Daemon {
    let daemon = test_daemon(dir).unwrap();
    call_as(&daemon, Actor::user(), json!({"query":""}))
        .await
        .unwrap();
    for (method, params) in [
        (
            "todo.create",
            json!({"title":"rotate","body":"rotate the token","owner":Actor::user()}),
        ),
        (
            "pad.create",
            json!({"name":"notes","text":"token rotation notes"}),
        ),
    ] {
        daemon
            .route(&mut test_conn(), method, params)
            .await
            .unwrap();
    }
    say(dir, "a1", "you", "renew the token");
    daemon
}

fn test_conn() -> Conn {
    let (events, _) = mpsc::unbounded_channel();
    Conn {
        attested: false,
        settings_granted: false,
        guest: None,
        actor: Actor::user(),
        peer: None,
        peer_key: None,
        events,
        output: None,
    }
}

#[tokio::test]
async fn c7707a_a_word_finds_an_agent_a_pad_and_a_todo_with_its_ranges() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = seeded(dir.path()).await;
    let id = agent(dir.path(), "Locksmith", "cut a token", "");
    let found = find(&daemon, "tok").await;
    assert_eq!(
        (&found["more"], &found["loose"]),
        (&json!(false), &json!(false))
    );
    let hit = |kind: &str| {
        found["hits"]
            .as_array()
            .unwrap()
            .iter()
            .find(|h| h["kind"] == kind)
            .unwrap()
            .clone()
    };
    assert_eq!(
        hit("agent"),
        json!({"kind":"agent","id":id,"title":"Locksmith","snippet":"cut a token","ranges":[{"start":6,"end":9}]})
    );
    assert_eq!(hit("pad")["ranges"], json!([{"start":0,"end":3}]));
    assert_eq!(hit("todo")["snippet"], "rotate the token");
}

#[tokio::test]
async fn c7707a_a_snippet_is_plain_text_that_starts_near_the_match() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = seeded(dir.path()).await;
    let body = format!(
        "{}🧭 see **the [walnut](https://example.test/a)**\n> desk {}",
        "far off words ".repeat(20),
        "and more ".repeat(60)
    );
    agent(dir.path(), "Joiner", &body, "");
    let found = find(&daemon, "walnut desk").await;
    let snippet = found["hits"][0]["snippet"].as_str().unwrap();
    assert!(
        snippet.starts_with("…") && snippet.contains("🧭 see the walnut desk and"),
        "{snippet}"
    );
    assert_eq!(snippet.chars().count(), 161);
    let units: Vec<u16> = snippet.encode_utf16().collect();
    let marked: Vec<String> = found["hits"][0]["ranges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|range| {
            let at = |end: &str| range[end].as_u64().unwrap() as usize;
            String::from_utf16(&units[at("start")..at("end")]).unwrap()
        })
        .collect();
    assert_eq!(marked, ["walnut", "desk"]);
    let lead = snippet.split("walnut").next().unwrap();
    assert!(lead.chars().count() <= 29, "{lead}");
}

#[tokio::test]
async fn c7707a_a_title_word_finds_its_pad_and_todo() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = seeded(dir.path()).await;
    let found = find(&daemon, "notes").await;
    assert_eq!(ids(&found, "pad"), ["notes"]);
    let found = find(&daemon, "rotate").await;
    assert_eq!(ids(&found, "todo"), ["1"]);
    assert_eq!(found["hits"][0]["title"], "rotate");
}

#[tokio::test]
async fn c7707b_words_match_as_case_and_accent_blind_prefixes_in_one_item() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = seeded(dir.path()).await;
    let id = agent(dir.path(), "Waiter", "Café résumé", "");
    assert_eq!(ids(&find(&daemon, "CAFE resu").await, "agent"), [id]);
    assert!(ids(&find(&daemon, "afé").await, "agent").is_empty());
}

#[tokio::test]
async fn c7707b_fts_syntax_in_a_query_is_literal() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = seeded(dir.path()).await;
    for query in [
        "\"",
        "token*",
        "-token",
        "NEAR(token",
        "title:token",
        "AND",
        "\"a\" OR",
        "((",
    ] {
        call_as(&daemon, Actor::user(), json!({"query":query}))
            .await
            .unwrap();
    }
    assert!(!ids(&find(&daemon, "-token").await, "todo").is_empty());
}

#[tokio::test]
async fn c7707b_a_blank_query_answers_nothing_and_the_cap_sets_more() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = seeded(dir.path()).await;
    for query in ["", "   ", "-- ** \"\""] {
        let found = find(&daemon, query).await;
        assert_eq!(
            (found["hits"].as_array().unwrap().len(), &found["more"]),
            (0, &json!(false))
        );
    }
    for n in 0..55 {
        agent(dir.path(), "Many", &format!("many words {n}"), "");
    }
    for (limit, count) in [(None, 50), (Some(5), 5), (Some(500), 50)] {
        let found = call_as(
            &daemon,
            Actor::user(),
            json!({"query":"many","limit":limit}),
        )
        .await
        .unwrap();
        assert_eq!(
            (found["hits"].as_array().unwrap().len(), &found["more"]),
            (count, &json!(true)),
            "{limit:?}"
        );
    }
    let id = agent(dir.path(), "Printer", "漢字の本", "");
    assert_eq!(ids(&find(&daemon, "漢").await, "agent"), [id]);
    assert!(ids(&find(&daemon, "m").await, "agent").is_empty());
}

#[tokio::test]
async fn c7707c_edit_delete_and_rollback_keep_the_index_with_its_rows() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = seeded(dir.path()).await;
    daemon
        .route(
            &mut test_conn(),
            "todo.update",
            json!({"id":1,"body":"rotate the secret"}),
        )
        .await
        .unwrap();
    daemon
        .route(
            &mut test_conn(),
            "pad.write",
            json!({"name":"notes","text":"secret notes"}),
        )
        .await
        .unwrap();
    let found = find(&daemon, "token").await;
    assert_eq!(ids(&found, "todo").len() + ids(&found, "pad").len(), 0);
    let found = find(&daemon, "secret").await;
    assert_eq!(
        (ids(&found, "todo"), ids(&found, "pad")),
        (vec!["1".to_string()], vec!["notes".to_string()])
    );

    let mut db = storage::connect(dir.path()).unwrap();
    let tx = db.transaction().unwrap();
    tx.execute(
        "INSERT INTO pads(key,name,text,updated_at) VALUES ('k','ghost','phantom',1)",
        [],
    )
    .unwrap();
    tx.rollback().unwrap();
    assert!(
        find(&daemon, "phantom").await["hits"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    db.execute(
        "UPDATE pads SET key = 'n2', name = 'renamed' WHERE key = 'notes'",
        [],
    )
    .ok();
    db.execute("UPDATE messages SET body = 'revised secret'", [])
        .unwrap();
    db.execute("DELETE FROM pads", []).unwrap();
    db.execute("DELETE FROM todos", []).unwrap();
    db.execute("DELETE FROM messages", []).unwrap();
    assert!(
        find(&daemon, "secret").await["hits"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(
        find(&daemon, "renew").await["hits"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    for table in [
        "todos_fts",
        "messages_fts",
        "pads_fts",
        "said_fts",
        "orders_fts",
        "details_fts",
    ] {
        db.execute(
            &format!("INSERT INTO {table}({table}) VALUES ('integrity-check')"),
            [],
        )
        .unwrap_or_else(|e| panic!("{table}: {e}"));
    }
}

#[tokio::test]
async fn c7707e_an_agent_call_is_refused_and_the_tool_list_does_not_move() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = seeded(dir.path()).await;
    let caller = Actor {
        kind: contracts::ActorKind::Agent,
        id: "a1".into(),
        parent: None,
    };
    let error = call_as(&daemon, caller, json!({"query":"token"}))
        .await
        .unwrap_err();
    assert_eq!(error.code, code::FORBIDDEN);
    let listed = contracts::methods::metadata();
    let row = listed.iter().find(|m| m.name == "search.find").unwrap();
    assert!(matches!(row.mcp, contracts::methods::McpChoice::None(_)));
}

fn agent(dir: &Path, name: &str, ask: &str, prompt: &str) -> String {
    let db = storage::connect(dir).unwrap();
    db.execute(
        "INSERT INTO nodes(kind, name, ord, work, spawn_prompt)
         VALUES ('agent', ?1, 0, json_object('kind', 'work', 'title', ?1, 'ask', ?2), ?3)",
        rusqlite::params![name, ask, prompt],
    )
    .unwrap();
    db.last_insert_rowid().to_string()
}

fn titles(found: &Value) -> Vec<String> {
    found["hits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|hit| hit["title"].as_str().unwrap().to_owned())
        .collect()
}

fn leave(dir: &Path, id: &str) {
    storage::connect(dir)
        .unwrap()
        .execute("DELETE FROM nodes WHERE id = ?1", [id])
        .unwrap();
}

#[tokio::test]
async fn c7707f_an_agent_is_found_by_what_it_was_asked_before_and_after_it_leaves_the_rail() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = seeded(dir.path()).await;
    let id = agent(
        dir.path(),
        "Mend The Kettle",
        "stop the lid rattling",
        "it whistles at noon",
    );
    for query in ["kettle", "lid rattling", "whistles noon"] {
        let found = find(&daemon, query).await;
        assert_eq!(ids(&found, "agent"), std::slice::from_ref(&id), "{query}");
        assert_eq!(found["hits"][0]["title"], "Mend The Kettle");
        assert_eq!(found["hits"][0]["removed"], Value::Null, "{query}");
    }
    let db = storage::connect(dir.path()).unwrap();
    db.execute("UPDATE nodes SET name = 'Teapot' WHERE id = ?1", [&id])
        .unwrap();
    leave(dir.path(), &id);
    let found = find(&daemon, "whistles").await;
    assert_eq!(ids(&found, "agent"), [id]);
    assert_eq!(found["hits"][0]["title"], "Teapot");
    assert_eq!(found["hits"][0]["removed"], true);
}

#[tokio::test]
async fn c7707f_an_agent_given_two_orders_is_one_hit_by_either() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = seeded(dir.path()).await;
    let id = agent(dir.path(), "Gardener", "prune the hedge", "");
    storage::connect(dir.path())
        .unwrap()
        .execute(
            "UPDATE nodes SET work = json_object('kind', 'work', 'title', 'Ponds', 'ask', 'prune the reeds') WHERE id = ?1",
            [&id],
        )
        .unwrap();
    for query in ["hedge", "reeds", "prune"] {
        assert_eq!(
            ids(&find(&daemon, query).await, "agent"),
            std::slice::from_ref(&id),
            "{query}"
        );
    }
}

#[tokio::test]
async fn c7707f_agents_that_carried_on_one_ask_are_one_hit_under_the_first_name() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = seeded(dir.path()).await;
    let ask = "weigh the anchor";
    let first = agent(dir.path(), "Bosun", ask, "");
    leave(dir.path(), &first);
    let second = agent(dir.path(), "Continues Bosun", ask, "");
    leave(dir.path(), &second);
    let found = find(&daemon, "anchor").await;
    assert_eq!(
        (titles(&found), ids(&found, "agent")),
        (vec!["Bosun".into()], vec![second])
    );
    let live = agent(dir.path(), "Continues Continues Bosun", ask, "");
    let found = find(&daemon, "anchor").await;
    assert_eq!(
        (titles(&found), ids(&found, "agent")),
        (vec!["Bosun".into()], vec![live])
    );
}

#[tokio::test]
async fn c7707h_hits_come_in_the_approved_tiers() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = seeded(dir.path()).await;
    let apart = format!("copper {} lantern", "and then some more ".repeat(6));
    let writer = agent(dir.path(), "Writer", "x", "");
    let gone_writer = agent(dir.path(), "Gone Writer", "y", "");
    let gone_asked = agent(dir.path(), "Gone Asked", "the copper lantern", "");
    let gone_named = agent(dir.path(), "Lantern Of Copper", "z", "");
    say(dir.path(), &writer, "you", "a copper lantern");
    say(dir.path(), &writer, "you", "one more copper lantern");
    say(dir.path(), &gone_writer, "you", "a copper lantern");
    say(dir.path(), "77", "78", "a copper lantern");
    agent(dir.path(), "Prompted", "w", "hang the copper lantern");
    agent(dir.path(), "Asked", &apart, "");
    for id in [&gone_writer, &gone_asked, &gone_named] {
        leave(dir.path(), id);
    }
    for (name, text) in [("Near", "a copper lantern"), ("Apart", apart.as_str())] {
        daemon
            .route(
                &mut test_conn(),
                "pad.create",
                json!({"name":name,"text":text}),
            )
            .await
            .unwrap();
    }
    let found = find(&daemon, "copper lantern").await;
    assert_eq!(
        titles(&found),
        [
            "Asked",
            "Lantern Of Copper",
            "Near",
            "Writer",
            "Gone Asked",
            "Gone Writer",
            "Apart",
            "Prompted",
        ]
    );
    assert_eq!(found["hits"][3]["said"], 2);
    assert_eq!(found["hits"][3]["id"], writer);
    assert_eq!(found["hits"][5]["removed"], true);
}

#[tokio::test]
async fn c7707i_a_misspelt_word_then_a_missing_word_answer_only_when_nothing_holds_them_all() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = seeded(dir.path()).await;
    agent(dir.path(), "Saddle", "polish the harness of horse 4417", "");
    for typo in ["harnes polsih", "hanress", "harmess"] {
        let found = find(&daemon, typo).await;
        assert_eq!(titles(&found), ["Saddle"], "{typo}");
        assert_eq!(found["loose"], true, "{typo}");
    }
    assert_eq!(
        titles(&find(&daemon, "polish harness tomorrow").await),
        ["Saddle"]
    );
    agent(dir.path(), "Harmless", "a harmess on purpose", "");
    assert_eq!(titles(&find(&daemon, "harmess").await), ["Harmless"]);
    for none in ["zebra", "hxrnxss", "arness", "4499"] {
        let found = find(&daemon, none).await;
        assert!(titles(&found).is_empty(), "{none}");
        assert_eq!(found["loose"], true, "{none}");
    }
}

#[tokio::test]
async fn c7707j_a_notice_roundup_wrote_is_no_hit() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = seeded(dir.path()).await;
    let id = agent(dir.path(), "Usher", "x", "");
    storage::connect(dir.path())
        .unwrap()
        .execute(
            "INSERT INTO messages(from_actor,to_id,kind,body,status,at)
             VALUES ('{\"kind\":\"ext\",\"id\":\"rupd\",\"parent\":null}',?1,'note','[wake] last: the velvet curtain','delivered',9)",
            [&id],
        )
        .unwrap();
    assert!(titles(&find(&daemon, "velvet").await).is_empty());
    say(dir.path(), &id, "you", "the velvet curtain");
    assert_eq!(titles(&find(&daemon, "velvet").await), ["Usher"]);
}

#[test]
fn c7707k_every_query_reads_through_an_index() {
    let dir = tempfile::tempdir().unwrap();
    let db = storage::connect(dir.path()).unwrap();
    for sql in crate::search::QUERIES {
        let mut explained = db.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        let words = vec!["1"; explained.parameter_count()];
        let plan: Vec<String> = explained
            .query_map(rusqlite::params_from_iter(words), |row| row.get(3))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert!(!plan.is_empty(), "{sql}");
        for step in &plan {
            let read = step.starts_with("SCAN");
            let indexed = step
                .split_once("VIRTUAL TABLE INDEX ")
                .is_some_and(|(_, index)| index.contains('M') || index.contains('='));
            assert!(!read || indexed, "{sql}: {plan:?}");
        }
    }
}

#[tokio::test]
async fn c7707l_a_removed_agent_reads_by_id_and_one_on_the_rail_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = seeded(dir.path()).await;
    let id = agent(dir.path(), "Cooper", "bind the barrel", "");
    let read = |actor: Actor| {
        let (daemon, id) = (&daemon, id.clone());
        async move {
            let mut conn = test_conn();
            conn.actor = actor;
            daemon
                .route_inner(&mut conn, "search.removedAgent", json!({ "id": id }))
                .await
        }
    };
    assert_eq!(read(Actor::user()).await.unwrap_err().code, code::NOT_FOUND);
    let db = storage::connect(dir.path()).unwrap();
    let last = json!({"kind":"work","title":"Hoop","ask":"seal the barrel","done":"it stays dry"});
    db.execute(
        "INSERT INTO instruction_revisions(agent, work) VALUES (?1, ?2)",
        [&id, &last.to_string()],
    )
    .unwrap();
    leave(dir.path(), &id);
    assert_eq!(
        read(Actor::user()).await.unwrap(),
        json!({"name":"Cooper","ask":"seal the barrel","done":"it stays dry"})
    );
    db.execute(
        "INSERT INTO touches(actor_kind, actor_id, verb, item, at) VALUES ('user', 'you', 'wrote', 'rail:' || ?1, 70)",
        [&id],
    )
    .unwrap();
    assert_eq!(
        read(Actor::user()).await.unwrap(),
        json!({"name":"Cooper","ask":"seal the barrel","done":"it stays dry","removed_at":70})
    );
    let caller = Actor {
        kind: contracts::ActorKind::Agent,
        id: "a1".into(),
        parent: None,
    };
    assert_eq!(read(caller).await.unwrap_err().code, code::FORBIDDEN);
}
