use super::*;

fn record(id: &str, state: ProgramState, msg: Option<&str>, applied: f64) -> Arc<Record> {
    Arc::new(Record {
        id: id.to_owned(),
        state,
        kind: None,
        progress: None,
        app: None,
        title: Some("title".to_owned()),
        msg: msg.map(str::to_owned),
        applied,
    })
}

fn kind(records: &[Arc<Record>]) -> Option<Kind> {
    fold(records, None, 0).map(|status| status.kind)
}

fn label(msg: Option<&str>) -> String {
    fold(&[record("", ProgramState::Idle, msg, 1.0)], None, 0)
        .unwrap()
        .label
}

#[test]
fn ps7_each_state_maps_to_its_kind_and_blocked_to_needs_you() {
    for (state, want) in [
        (ProgramState::Idle, Kind::Idle),
        (ProgramState::Working, Kind::Working),
        (ProgramState::Done, Kind::Done),
        (ProgramState::Error, Kind::Error),
        (ProgramState::Blocked, Kind::NeedsYou),
    ] {
        assert_eq!(kind(&[record("", state, None, 1.0)]), Some(want));
    }
    assert_eq!(kind(&[]), None);
}

#[test]
fn ps7_the_most_urgent_record_wins_and_ties_go_to_the_latest() {
    let all = [
        record("a", ProgramState::Done, None, 5.0),
        record("b", ProgramState::Idle, None, 4.0),
        record("c", ProgramState::Working, None, 3.0),
        record("d", ProgramState::Blocked, None, 2.0),
        record("e", ProgramState::Error, None, 1.0),
    ];
    assert_eq!(kind(&all), Some(Kind::Error));
    assert_eq!(kind(&all[..4]), Some(Kind::NeedsYou));
    assert_eq!(kind(&all[..3]), Some(Kind::Working));
    assert_eq!(kind(&all[..2]), Some(Kind::Idle));
    let tie = [
        record("a", ProgramState::Working, Some("old"), 1.0),
        record("b", ProgramState::Working, Some("new"), 2.0),
    ];
    assert_eq!(fold(&tie, None, 0).unwrap().label, "new");
}

#[test]
fn ps7_label_is_msg_then_title_and_is_cut_to_one_line() {
    assert_eq!(label(Some("tests")), "tests");
    assert_eq!(label(None), "title");
    assert_eq!(label(Some("one\ntwo")), "one");
    let cut = label(Some(&"x".repeat(300)));
    assert_eq!(cut.chars().count(), 200);
    assert!(cut.ends_with('…'));
    assert_eq!(label(Some(&"y".repeat(200))), "y".repeat(200));
    assert_eq!(label(Some("<b>&amp;")), "<b>&amp;");
}

#[test]
fn ps7_since_changes_only_when_the_kind_changes() {
    let first = fold(&working("a", 1.0), None, 100).unwrap();
    let again = fold(&working("b", 2.0), Some(&first), 900).unwrap();
    assert_eq!(
        (again.since, again.label.as_str(), again.finished.as_str()),
        (100, "b", "0")
    );
    let done = fold(
        &[record("", ProgramState::Done, None, 3.0)],
        Some(&again),
        950,
    )
    .unwrap();
    assert_eq!(done.since, 950);
}

fn working(msg: &str, applied: f64) -> Vec<Arc<Record>> {
    vec![record("", ProgramState::Working, Some(msg), applied)]
}

fn labels(events: &[EventData]) -> Vec<Option<String>> {
    events
        .iter()
        .map(|event| match event {
            EventData::TerminalStatus(e) => e.status.as_ref().map(|s| s.label.clone()),
            other => panic!("{other:?}"),
        })
        .collect()
}

#[test]
fn ps8_status_events_are_coalesced_per_terminal_and_the_last_is_delivered() {
    let statuses = Statuses::default();
    assert_eq!(
        labels(&statuses.changed("1", &working("a", 1.0), 0)),
        [Some("a".into())]
    );
    assert!(statuses.changed("1", &working("b", 2.0), 10).is_empty());
    assert!(statuses.changed("1", &working("c", 3.0), 20).is_empty());
    assert_eq!(statuses.changed("2", &working("z", 4.0), 30).len(), 1);
    assert_eq!(statuses.next_due(), Some(250));
    assert!(statuses.due(249).is_empty());
    assert_eq!(labels(&statuses.due(250)), [Some("c".into())]);
    assert_eq!(statuses.next_due(), None);
    assert!(statuses.changed("1", &working("c", 5.0), 600).is_empty());
    assert_eq!(statuses.changed("1", &working("d", 6.0), 700).len(), 1);
    assert!(statuses.changed("1", &working("e", 7.0), 710).is_empty());
    assert!(statuses.changed("1", &working("d", 8.0), 720).is_empty());
    assert!(statuses.due(1000).is_empty());
}

#[test]
fn ps8_a_removed_terminal_loses_its_status_once() {
    let statuses = Statuses::default();
    statuses.changed("1", &working("a", 1.0), 0);
    assert_eq!(labels(&statuses.changed("1", &[], 500)), [None]);
    assert!(statuses.changed("1", &[], 600).is_empty());
    assert!(statuses.changed("9", &[], 700).is_empty());
}

#[tokio::test]
async fn ay12_lagged_program_status_resyncs_current_mirror_records_to_agents_and_bus() {
    let project = tempfile::tempdir().unwrap();
    let dir = project.path().join(".roundup");
    std::fs::create_dir(&dir).unwrap();
    let db = storage::connect(&dir).unwrap();
    db.execute(
        "INSERT OR IGNORE INTO nodes(id,kind,name,parent,ord) VALUES(1,'agent','Agy',NULL,0)",
        [],
    )
    .unwrap();
    drop(db);

    let bus = rpc::Bus::new();
    let mut bus_rx = bus.subscribe();
    let terminals = Arc::new(terminal::Terminals::open(&dir, bus.clone()).unwrap());
    let agents = Arc::new(
        agents::Agents::open(
            project.path(),
            &dir,
            bus.clone(),
            terminals.clone(),
            agents::Quiet::default().shared(),
        )
        .unwrap(),
    );
    let t1 = terminals.open_read_only("1", 80, 24).unwrap();
    let t2 = terminals.open_read_only("2", 80, 24).unwrap();
    agents
        .start_in_terminal_for_test("1", &t1, Some("agy"), None)
        .unwrap();

    let changes = terminals.subscribe_status();
    terminals.feed_status_for_test(
        &t1,
        b"\x1b]7501;state=blocked:kind=permission:app=antigravity:msg=QXBwcm92ZSBNY3BUb29sOiBwcm9iZW1jcF9wcm9iZW1jcC9wcm9iZV9waW5n\x07",
    );
    for step in 0..1_040 {
        let report = format!("\x1b]7501;state=working:app=antigravity:id=s{step}\x07");
        terminals.feed_status_for_test(&t2, report.as_bytes());
    }

    let statuses = Arc::new(Statuses::default());
    let task = tokio::spawn(Arc::clone(&statuses).run(
        changes,
        bus.clone(),
        Arc::clone(&terminals),
        Arc::clone(&agents),
    ));

    let (mut agent_needs_you, mut terminal_needs_you) = (false, false);
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        while !(agent_needs_you && terminal_needs_you) {
            let Ok(event) = bus_rx.recv().await else {
                continue;
            };
            match &event.data {
                EventData::AgentStatus(status)
                    if status.id == "1"
                        && status.status.kind == Kind::NeedsYou
                        && status.status.label
                            == "Approve McpTool: probemcp_probemcp/probe_ping" =>
                {
                    agent_needs_you = true;
                }
                EventData::TerminalStatus(status)
                    if status.id == t1
                        && status.status.as_ref().is_some_and(|s| {
                            s.kind == Kind::NeedsYou
                                && s.label == "Approve McpTool: probemcp_probemcp/probe_ping"
                        }) =>
                {
                    terminal_needs_you = true;
                }
                _ => {}
            }
        }
    })
    .await
    .expect("lagged program_status must resync needs-you to agents and bus");

    let listed = terminals.list().await;
    let t1_status = listed
        .into_iter()
        .find(|entry| entry.id == t1)
        .and_then(|entry| entry.status)
        .expect("terminal.list carries resynced status");
    assert_eq!(t1_status.kind, Kind::NeedsYou);
    assert_eq!(
        t1_status.label,
        "Approve McpTool: probemcp_probemcp/probe_ping"
    );
    task.abort();
}
