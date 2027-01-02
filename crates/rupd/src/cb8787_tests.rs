use std::time::{Duration, Instant};

fn row(name: &str) -> contracts::BusyRow {
    rpc::busy::snapshot()
        .into_iter()
        .find(|row| row.name == name)
        .unwrap()
}

fn spin(cpu: Duration) {
    let began = Instant::now();
    while began.elapsed() < cpu {
        std::hint::black_box(0);
    }
}

#[test]
fn cb8787a_a_spinning_pass_shows_its_cpu_and_a_sleeping_pass_shows_none() {
    let pass = rpc::busy::pass("cb8787a_spin");
    spin(Duration::from_millis(50));
    drop(pass);
    let pass = rpc::busy::pass("cb8787a_sleep");
    std::thread::sleep(Duration::from_millis(50));
    drop(pass);
    let (spun, slept) = (row("cb8787a_spin"), row("cb8787a_sleep"));
    assert!(spun.cpu_ms >= 40.0, "{spun:?}");
    assert!(slept.cpu_ms < 5.0 && slept.wall_ms >= 50.0, "{slept:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cb8787a_a_method_counts_each_stretch_on_the_thread_that_ran_it() {
    rpc::busy::method_scope("cb8787a_method", async {
        spin(Duration::from_millis(25));
        tokio::time::sleep(Duration::from_millis(20)).await;
        spin(Duration::from_millis(25));
    })
    .await;
    let got = row("cb8787a_method");
    assert!(got.cpu_ms >= 40.0 && got.wall_ms >= 70.0, "{got:?}");
}

mod scaling {
    use std::sync::Arc;

    use crate::oc8734_tests::{Fixture, allocated, fixture_of};
    use crate::workstream_state::Tell;

    type Tick = fn(Arc<Fixture>) -> (usize, u64);

    fn digest(f: Arc<Fixture>) -> (usize, u64) {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (mut fold, seen, settlements) = runtime.block_on(f.seed_digest());
        let event = contracts::EventData::TodoDeleted(contracts::todo::TodoId { id: 999_999 });
        let before = f.read_count();
        let bytes = allocated(f.fold_digest(&mut fold, &seen, &settlements, &event));
        (f.read_count() - before, bytes)
    }

    fn tell(f: Arc<Fixture>) -> (usize, u64) {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (tell, mut last) = (Tell::default(), None);
        runtime.block_on(f.state(&tell, &mut last));
        let before = f.read_count();
        let bytes = allocated(f.state(&tell, &mut last));
        (f.read_count() - before, bytes)
    }

    fn clock(f: Arc<Fixture>) -> (usize, u64) {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let messages =
            ::messages::Messages::open(dir.path(), rpc::Bus::new(), f.rail_module()).unwrap();
        runtime.block_on(messages.clock_pass());
        let before = f.read_count();
        let bytes = allocated(async {
            messages.clock_pass().await;
        });
        (f.read_count() - before, bytes)
    }

    const GUARDED: &[(&str, Tick)] = &[
        ("push_flush", clock),
        ("push_once", digest),
        ("sweep", clock),
        ("tell_changes", tell),
    ];

    const UNGUARDED: &[&str] = &[
        "ci_tap",
        "github_poll",
        "pr_watch",
        "lease_tick",
        "machines_list",
        "nearest_word_scan",
        "program_status_due",
        "resume_turn",
    ];

    #[test]
    fn cb8787f_a_tick_costs_the_same_at_100x_the_store() {
        for (name, tick) in GUARDED {
            let (small_reads, small) = tick(Arc::new(fixture_of(10, 50, 10)));
            let (big_reads, big) = tick(Arc::new(fixture_of(100, 5_000, 1_000)));
            assert_eq!(small_reads, big_reads, "{name} reads more at 100x");
            assert!(big < 1_000_000, "{name} allocated {big} bytes at 100x");
            assert!(
                big.abs_diff(small) * 10 <= small.max(1),
                "{name} allocated {small} bytes at 1x and {big} at 100x"
            );
        }
    }

    async fn lagged_rescan(notes: usize) -> (u64, usize, Vec<String>) {
        use crate::auto_tests::{as_door, call, door, running_daemon};
        use serde_json::json;
        let dir = tempfile::tempdir().unwrap();
        let daemon = Arc::new(running_daemon(dir.path()));
        let door = door(&daemon).await;
        for name in ["first", "second"] {
            call(&daemon, "pad.create", json!({"name": name, "text": "x"})).await;
            as_door(
                &daemon,
                &door,
                "pad.need",
                json!({"name": name, "kind": "read", "why": "read me"}),
            )
            .await;
        }
        let mut asked = 0;
        for index in 0..notes {
            let sent = as_door(
                &daemon,
                &door,
                "message.send",
                json!({"to": "you", "kind": "note", "body": format!("n{index}")}),
            )
            .await;
            asked = sent["id"].as_u64().unwrap();
        }
        for _ in 0..2 {
            call(
                &daemon,
                "message.send",
                json!({"to": door, "kind": "note", "body": "picked", "replyTo": asked}),
            )
            .await;
        }
        let mut replies = 0;
        let bytes = allocation_counter::measure(|| {
            replies = crate::idle_end::lagged_replies(&daemon.sender)
                .unwrap()
                .len();
        })
        .bytes_total;
        daemon.start_pad_answer_clear();
        for _ in 0..2_000 {
            daemon.bus.emit(
                contracts::Actor::user(),
                contracts::EventData::TerminalChanged,
            );
        }
        let cleared = Box::pin(crate::test_support::until_async(
            std::time::Duration::from_secs(10),
            "the lagged rescan clears both needs",
            async || {
                let pads = call(&daemon, "pad.list", json!({})).await;
                let cleared: Vec<String> = pads
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|pad| pad["need"].is_null())
                    .map(|pad| pad["name"].as_str().unwrap().to_owned())
                    .collect();
                (cleared.len() == 2).then_some(cleared)
            },
        ))
        .await;
        let mut cleared = cleared;
        cleared.sort();
        (bytes, replies, cleared)
    }

    #[tokio::test]
    async fn cb8787l_a_lagged_answer_rescan_costs_the_same_at_100x_the_messages() {
        let (small, small_replies, small_cleared) = lagged_rescan(2).await;
        let (big, big_replies, big_cleared) = lagged_rescan(200).await;
        assert_eq!(small_replies, 2);
        assert_eq!(big_replies, small_replies, "the rescan reads non-replies");
        assert_eq!(small_cleared, ["first", "second"]);
        assert_eq!(big_cleared, small_cleared);
        assert!(
            big.abs_diff(small) * 10 <= small.max(1),
            "rescan allocated {small} bytes at 1x and {big} at 100x"
        );
    }

    #[test]
    fn cb8787f_every_listed_pass_has_a_scaling_guard() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut named = std::collections::BTreeSet::new();
        for krate in [env!("CARGO_PKG_NAME"), "messages"] {
            let mut dirs = vec![root.join(krate).join("src")];
            while let Some(dir) = dirs.pop() {
                for entry in std::fs::read_dir(dir).unwrap().flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        dirs.push(path);
                    } else if path.extension().is_some_and(|e| e == "rs") {
                        let text = std::fs::read_to_string(&path).unwrap();
                        for part in text.split("busy::pass(\"").skip(1) {
                            if let Some((name, _)) = part.split_once('"')
                                && !name.starts_with("cb8787")
                            {
                                named.insert(name.to_owned());
                            }
                        }
                    }
                }
            }
        }
        let listed: std::collections::BTreeSet<String> = GUARDED
            .iter()
            .map(|(name, _)| *name)
            .chain(UNGUARDED.iter().copied())
            .map(str::to_owned)
            .collect();
        assert_eq!(
            named, listed,
            "a pass is named in the source or the guards only"
        );
    }
}

mod reads {
    use serde_json::{Value, json};
    use std::time::Duration;

    use crate::auto_tests::call;
    use crate::oc8734_tests::allocated;

    const GUARDED: &[(&str, Option<(&str, u64)>)] = &[
        ("rail.tree", Some(("one node per Rail row", 10))),
        ("terminal.list", None),
        (
            "project.resources",
            Some(("one Rail row read per Rail row", 10)),
        ),
        (
            "agent.worktreeState",
            Some(("one Rail load per node lookup", 10)),
        ),
        (
            "agent.signal",
            Some(("one node per Rail row, republished", 10)),
        ),
        ("todo.list", Some(("one Todo per row", 100))),
        (
            "todo.listHanded",
            Some(("one Hand-off per handed Todo", 100)),
        ),
        ("import.list", None),
        ("action.list", None),
        ("api.list", None),
        ("config.read", None),
        ("link.read", None),
        ("machine.list", None),
        ("models.list", None),
        ("pad.read", None),
        ("board.read", None),
        ("panel.read", None),
        ("phone.list", None),
        ("terminal.read", None),
    ];

    const EXEMPT: &[(&str, &str)] = &[
        ("ask.list", "payload grows by design: one row per open ask"),
        (
            "deliverable.list",
            "payload grows by design: one row per deliverable",
        ),
        (
            "engines.read",
            "waits on each Engine's own limit program, once per press of Read again",
        ),
        (
            "extension.list",
            "payload grows by design: one row per Extension",
        ),
        (
            "message.list",
            "payload grows by design: one row per Message returned",
        ),
        (
            "history.read",
            "payload grows by design: one row per record up to the limit",
        ),
        ("pad.list", "payload grows by design: one row per Pad"),
    ];

    const HELD: &[(&str, &str)] = &[
        ("pad.delete", "pad.delete"),
        ("message.reconcileWork", "message.reconcileWork"),
        ("agent.printedCommands", "agent.printedCommands"),
    ];

    const HM8660B: &[&str] = &[
        "rail.tree",
        "agent.signal",
        "agent.worktreeState",
        "pad.list",
        "pad.delete",
        "message.reconcileWork",
        "agent.printedCommands",
        "link.read",
        "import.list",
    ];

    #[test]
    fn rc8901g_every_read_method_is_guarded() {
        let is_read = |name: &str| {
            let last = name.rsplit('.').next().unwrap_or(name);
            ["list", "listHanded", "read", "tree", "made"].contains(&last)
                || last.starts_with("waiting_")
        };
        for (method, reason) in EXEMPT {
            assert!(!reason.is_empty(), "{method} names no reason");
            assert!(
                !reason.starts_with("unmeasured"),
                "{method} is exempt as unmeasured"
            );
            assert!(
                !GUARDED.iter().any(|(guarded, _)| guarded == method),
                "{method} is guarded and exempt"
            );
        }
        let missing: Vec<&str> = contracts::methods::METHODS
            .iter()
            .map(|method| method.name)
            .filter(|name| is_read(name))
            .filter(|name| {
                !GUARDED.iter().any(|(guarded, _)| guarded == name)
                    && !EXEMPT.iter().any(|(exempt, _)| exempt == name)
            })
            .collect();
        assert!(
            missing.is_empty(),
            "a read method has no scaling guard: {missing:?}"
        );
        let unlisted: Vec<&&str> = HM8660B
            .iter()
            .filter(|name| {
                !GUARDED.iter().any(|(guarded, _)| guarded == *name)
                    && !EXEMPT.iter().any(|(exempt, _)| exempt == *name)
                    && !HELD.iter().any(|(blocked, _)| blocked == *name)
            })
            .collect();
        assert!(
            unlisted.is_empty(),
            "a hot read is in no list: {unlisted:?}"
        );
        for (method, case) in HELD {
            assert!(HM8660B.contains(method), "{method} is in HELD but not hot");
            assert_eq!(method, case);
            assert!(
                !GUARDED.iter().any(|(guarded, _)| guarded == method),
                "{method} is in HELD and GUARDED"
            );
        }
    }

    async fn store(
        workstreams: usize,
        todos: usize,
    ) -> (tempfile::TempDir, crate::Daemon, String, Value, String) {
        let dir = tempfile::tempdir().unwrap();
        let daemon = crate::auto_tests::running_daemon(dir.path());
        let mut first = String::new();
        for index in 0..workstreams {
            let node = call(
                &daemon,
                "rail.createWorkstream",
                json!({"name": format!("w{index}")}),
            )
            .await;
            if index == 0 {
                first = node["id"].as_str().unwrap().into();
            }
        }
        for index in 0..todos {
            call(
                &daemon,
                "todo.create",
                json!({"title": format!("t{index}"), "owner": Value::Null}),
            )
            .await;
        }
        for index in 0..todos / 10 {
            call(
                &daemon,
                "pad.create",
                json!({"name": format!("p{index}"), "text": "x"}),
            )
            .await;
        }
        let agent = crate::auto_tests::door(&daemon).await;
        let node = call(&daemon, "rail.tree", Value::Null)
            .await
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["id"] == agent)
            .unwrap()
            .clone();
        let signal =
            json!({"id":agent,"attempt":node["attempt"],"payload":{"hook_event_name":"Stop"}});
        let rows: Vec<String> = (0..200).map(|index| format!("r{index}")).collect();
        let elements = rows
            .iter()
            .map(|id| {
                (
                    id.clone(),
                    contracts::extension::Element::Text {
                        text: id.clone(),
                        quiet: None,
                        error: None,
                        link: None,
                    },
                )
            })
            .chain([(
                "root".to_string(),
                contracts::extension::Element::Stack {
                    children: rows.clone(),
                },
            )])
            .collect();
        daemon.extensions.show_for_test(
            "hum",
            contracts::extension::Panel {
                root: "root".into(),
                elements,
            },
        );
        let spawned = call(
            &daemon,
            "terminal.spawn",
            json!({"cwd": dir.path(), "command": ["sh", "-c", "echo hi; sleep 600"], "env": {}, "cols": 80, "rows": 24}),
        )
        .await;
        let terminal: String = spawned["id"].as_str().unwrap().into();
        let mut ticks = tokio::time::interval(Duration::from_millis(50));
        for _ in 0..100 {
            ticks.tick().await;
            let read = call(
                &daemon,
                "terminal.read",
                json!({"id": terminal, "after": 0}),
            )
            .await;
            if read["text"].as_str().is_some_and(|text| !text.is_empty()) {
                break;
            }
        }
        (dir, daemon, first, signal, terminal)
    }

    async fn bytes(workstreams: usize, todos: usize) -> Vec<u64> {
        let (_dir, daemon, id, signal, terminal) = store(workstreams, todos).await;
        let daemon = std::sync::Arc::new(daemon);
        let mut sizes = Vec::new();
        for (method, _) in GUARDED {
            let params = match *method {
                "agent.worktreeState" => json!({"id": id}),
                "agent.signal" => signal.clone(),
                "project.resources" => json!({"id": id}),
                "import.list" => json!({"period": "day"}),
                "pad.read" => json!({"name": "p0"}),
                "link.read" => json!({"url": "roundup://pad/p0"}),
                "panel.read" => json!({"dir": "hum"}),
                "terminal.read" => json!({"id": terminal, "after": 0}),
                _ => Value::Null,
            };
            let request = json!({"id":1,"method":method,"params":params}).to_string();
            let _ = crate::tests::ask(&daemon, &request).await;
            let daemon = daemon.clone();
            let method = *method;
            let bytes = tokio::task::spawn_blocking(move || {
                allocated(async move {
                    let reply = crate::tests::ask(&daemon, &request).await;
                    if matches!(method, "terminal.read" | "panel.read") {
                        assert!(reply.get("error").is_none(), "{method}: {reply}");
                    }
                    if method == "panel.read" {
                        assert!(reply["result"]["panel"].is_object(), "{reply}");
                    }
                    if method == "terminal.read" {
                        assert!(
                            reply["result"]["text"]
                                .as_str()
                                .is_some_and(|t| !t.is_empty()),
                            "{reply}"
                        );
                    }
                })
            })
            .await
            .unwrap();
            sizes.push(bytes);
        }
        sizes
    }

    const EVENT_TRIGGERED: &[(&str, &str, &str)] = &[];

    #[test]
    fn rt8881d_every_event_triggered_method_is_guarded_or_named() {
        let state =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop/src/state");
        for file in ["rail.ts", "worktrees.ts"] {
            let text = std::fs::read_to_string(state.join(file)).unwrap();
            for name in text
                .split(".rpc(\"")
                .skip(1)
                .filter_map(|rest| rest.split('"').next())
            {
                let is_read = ["tree", "list", "resources", "worktreeState"]
                    .iter()
                    .any(|end| name.ends_with(&format!(".{end}")));
                assert!(
                    !is_read || GUARDED.iter().any(|(method, _)| *method == name),
                    "{file} reads {name} on an event with no guard"
                );
            }
        }
        for (method, reason, test) in EVENT_TRIGGERED {
            assert!(!reason.is_empty(), "{method} names no reason");
            let source =
                include_str!("rt8881_tests.rs").to_string() + include_str!("cb8787_tests.rs");
            assert!(
                source.contains(&format!("fn {test}")),
                "{method} names a missing test {test}"
            );
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn cb8787g_an_app_read_costs_the_same_at_100x_the_store() {
        let (small, big) = (bytes(10, 20).await, bytes(100, 2_000).await);
        for (((method, grows), small), big) in GUARDED.iter().zip(small).zip(big) {
            let allowed = match grows {
                Some((_, factor)) => small * factor * 11 / 10,
                None => small + small / 10,
            };
            assert!(
                big <= allowed,
                "{method} allocated {small} bytes at 1x and {big} at 100x ({grows:?})"
            );
        }
    }
}

#[test]
fn fc8936a_rows_cover_ninety_percent_of_process_cpu() {
    use rpc::busy::{ThreadReading, covers_ninety_percent, thread_rows};
    let thread = |name: &str, cpu_ms| ThreadReading {
        name: name.into(),
        cpu_ms,
    };
    let threads = [
        thread("daemon-runtime-1", 400.0),
        thread("daemon-runtime-2", 300.0),
        thread("daemon-watcher", 120.0),
        thread("daemon-blocking-1", 80.0),
    ];
    let rows = thread_rows(&threads, 100.0, 950.0);
    let cpu = |kind| rows.iter().find(|row| row.kind == kind).unwrap().cpu_ms;

    assert_eq!(cpu(contracts::BusyKind::Runtime), 750.0);
    assert_eq!(cpu(contracts::BusyKind::Watcher), 120.0);
    assert_eq!(cpu(contracts::BusyKind::Blocking), 80.0);
    assert_eq!(cpu(contracts::BusyKind::Child), 100.0);
    assert!(covers_ninety_percent(&rows, 1100.0));
    assert!(!covers_ninety_percent(&rows, 1200.0));
}

mod rail_event_reads {
    use std::path::Path;

    use contracts::{Actor, ActorKind};
    use rusqlite::{Connection, StatementStatus};

    use crate::oc8734_tests::thread_cpu_nanos;

    fn project_db(dir: &Path) -> Connection {
        let mut found = Vec::new();
        let mut dirs = vec![dir.to_path_buf()];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    dirs.push(path);
                } else if path.extension().is_some_and(|e| e == "db") {
                    found.push(path);
                }
            }
        }
        let path = found
            .into_iter()
            .find(|path| {
                Connection::open(path).is_ok_and(|db| {
                    db.query_row(
                        "SELECT 1 FROM sqlite_schema WHERE name='messages'",
                        [],
                        |_| Ok(()),
                    )
                    .is_ok()
                })
            })
            .unwrap();
        let db = Connection::open(path).unwrap();
        db.busy_timeout(std::time::Duration::from_secs(10)).unwrap();
        db
    }

    fn agent(id: &str) -> String {
        serde_json::to_string(&Actor {
            kind: ActorKind::Agent,
            id: id.into(),
            parent: None,
        })
        .unwrap()
    }

    fn seed_messages(db: &Connection, count: usize) {
        let from = agent("7");
        db.execute(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<?1)
             INSERT INTO messages(from_actor,to_id,kind,body,status,at)
             SELECT ?2,'0','note','note '||i,'delivered',i FROM n",
            rusqlite::params![count as i64, agent("8")],
        )
        .unwrap();
        db.execute(
            "INSERT INTO messages(from_actor,to_id,kind,body,status,at) VALUES (?1,'0','question','q','delivered',1)",
            [from],
        )
        .unwrap();
        let asked = db.last_insert_rowid();
        db.execute(
            "INSERT INTO messages(from_actor,to_id,kind,body,reply_to,status,at) VALUES (?1,'7','note','a',?2,'delivered',2)",
            rusqlite::params![agent("0"), asked],
        )
        .unwrap();
    }

    fn seed_deliveries(db: &Connection, agents: usize, each: usize) {
        db.execute(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<?1)
             INSERT INTO instruction_revisions(agent,message,text) SELECT CAST(i AS TEXT),i,'t' FROM n",
            [agents as i64],
        )
        .unwrap();
        db.execute(
            "WITH RECURSIVE k(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM k WHERE i<?1)
             INSERT INTO instruction_deliveries(revision,attempt,text,state,cause)
             SELECT r.revision,'1','t',
                    CASE WHEN k.i=?1 AND r.revision<=30 THEN 'refused' ELSE 'submitted' END,
                    CASE WHEN k.i=?1 AND r.revision<=30 THEN 'why' END
             FROM k, instruction_revisions r ORDER BY k.i, r.revision",
            [each as i64],
        )
        .unwrap();
    }

    fn cost(mut run: impl FnMut()) -> u64 {
        (0..5)
            .map(|_| {
                let before = thread_cpu_nanos();
                for _ in 0..100 {
                    run();
                }
                (thread_cpu_nanos() - before) / 100
            })
            .min()
            .unwrap()
    }

    fn same_within_a_tenth(name: &str, small: u64, big: u64) {
        assert!(
            big * 10 <= small * 11 + 50_000,
            "{name} costs {small} at 1x and {big} at 100x"
        );
    }

    fn undelivered(each: usize) -> (i32, Vec<(String, String)>) {
        let dir = storage::fixture().unwrap();
        let db = storage::connect(dir.path()).unwrap();
        seed_deliveries(&db, 100, each);
        let mut query = db.prepare(agents::UNDELIVERED_SQL).unwrap();
        let rows = query
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        (query.get_status(StatementStatus::VmStep), rows)
    }

    #[test]
    fn cb8787i_a_view_build_costs_the_same_at_100x_the_deliveries() {
        let (small, shown) = undelivered(10);
        let (big, shown_again) = undelivered(1_000);
        assert_eq!(shown.len(), 30);
        assert_eq!(shown, shown_again);
        assert!(
            i64::from(big) * 10 <= i64::from(small) * 11,
            "{small} SQLite steps at 1x and {big} at 100x"
        );
    }

    fn waiting(count: usize) -> (u64, Option<u32>, usize) {
        let dir = tempfile::tempdir().unwrap();
        let messages = ::messages::Messages::open(
            dir.path(),
            rpc::Bus::new(),
            crate::oc8734_tests::fixture_of(2, 0, 0).rail_module(),
        )
        .unwrap();
        seed_messages(&project_db(dir.path()), count);
        let (mut last, mut replies) = (None, 0);
        let spent = cost(|| {
            last = messages.last_question_from("7").unwrap().map(|m| m.id);
            replies = messages
                .replies_to(last.unwrap())
                .unwrap()
                .iter()
                .filter(|r| r.status != contracts::message::MessageStatus::Pending)
                .count();
        });
        (spent, last, replies)
    }

    #[test]
    fn cb8787j_a_job_wait_costs_the_same_at_100x_the_messages() {
        let (small, asked, answers) = waiting(150);
        let (big, asked_again, answers_again) = waiting(15_000);
        assert_eq!((asked.is_some(), answers), (true, 1));
        assert_eq!(answers, answers_again);
        assert_eq!(asked.is_some(), asked_again.is_some());
        same_within_a_tenth("a Job wait", small, big);
    }

    fn tell_pass(scale: usize) -> (u64, i32, Vec<(String, bool, bool)>) {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let daemon = crate::auto_tests::running_daemon(dir.path());
        runtime.block_on(async {
            crate::auto_tests::call(
                &daemon,
                "rail.createWorkstream",
                serde_json::json!({"name": "w"}),
            )
            .await;
        });
        let db = project_db(dir.path());
        seed_messages(&db, 150 * scale);
        seed_deliveries(&db, 100, 10 * scale);
        let mut undelivered = db.prepare(agents::UNDELIVERED_SQL).unwrap();
        let shown = undelivered.query_map([], |_| Ok(())).unwrap().count();
        assert_eq!(shown, 30);
        let steps = undelivered.get_status(StatementStatus::VmStep);
        drop(undelivered);
        let acts = crate::acts::Acts::new(&daemon);
        runtime.block_on(acts.tell());
        let spent = cost(|| runtime.block_on(acts.tell()));
        let marks = runtime
            .block_on(daemon.reader().rail())
            .unwrap()
            .iter()
            .map(|node| {
                let agent = node.agent();
                (
                    node.id.clone(),
                    agent.is_some_and(|a| a.can_call_it_a_day),
                    agent.is_some_and(|a| a.can_pick_up),
                )
            })
            .collect();
        (spent, steps, marks)
    }

    #[test]
    fn cb8787k_a_tell_pass_costs_the_same_at_100x_the_store() {
        let (small, small_steps, marks) = tell_pass(1);
        let (big, big_steps, marks_again) = tell_pass(100);
        assert_eq!(marks, marks_again);
        assert_eq!(small_steps, big_steps, "a tell pass steps more at 100x");
        assert!(
            big * 10 <= small * 11 + 400_000,
            "a tell pass costs {small} at 1x and {big} at 100x"
        );
    }

    static STEPS: std::sync::Mutex<Vec<(String, i32)>> = std::sync::Mutex::new(Vec::new());

    fn count_steps(event: rusqlite::trace::TraceEvent<'_>) {
        if let rusqlite::trace::TraceEvent::Profile(statement, _) = event
            && let Ok(mut steps) = STEPS.lock()
        {
            steps.push((
                statement.sql().into_owned(),
                statement.get_status(StatementStatus::VmStep),
            ));
        }
    }

    fn tell_steps(scale: usize) -> Vec<(String, i32)> {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let dir = tempfile::tempdir().unwrap();
        storage::watch(dir.path(), count_steps);
        let daemon = crate::auto_tests::running_daemon(dir.path());
        runtime.block_on(async {
            crate::auto_tests::call(
                &daemon,
                "rail.createWorkstream",
                serde_json::json!({"name": "w"}),
            )
            .await;
        });
        let db = project_db(dir.path());
        seed_messages(&db, 150 * scale);
        seed_deliveries(&db, 100, 10 * scale);
        let acts = crate::acts::Acts::new(&daemon);
        runtime.block_on(acts.tell());
        STEPS.lock().unwrap().clear();
        runtime.block_on(acts.tell());
        let mut steps = std::mem::take(&mut *STEPS.lock().unwrap());
        steps.sort();
        steps
    }

    #[test]
    fn cb8787m_every_tell_statement_steps_the_same_at_100x_the_store() {
        let small = tell_steps(1);
        let big = tell_steps(100);
        assert!(!small.is_empty());
        assert_eq!(small, big);
    }
}
