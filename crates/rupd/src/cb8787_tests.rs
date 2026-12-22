//! CB8787: the Daemon counts the CPU it uses.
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
    //! CB8787f: a periodic pass over an unchanged store costs the same at 100x the store.
    use std::sync::Arc;

    use crate::oc8734_tests::{Fixture, allocated, fixture_of};
    use crate::workstream_state::Tell;

    /// One tick over an unchanged store: the reads it makes and the bytes it allocates.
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

    /// A pass of the push clock (`push_flush` then `sweep`) of a Messages runtime over the store's Rail.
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

    /// Each pass `daemon.busy` names, with the tick that guards it.
    const GUARDED: &[(&str, Tick)] = &[
        ("push_flush", clock),
        ("push_once", digest),
        ("sweep", clock),
        ("tell_changes", tell),
    ];

    /// Passes that stay unguarded, each with why; a pass absent from both lists fails.
    const UNGUARDED: &[&str] = &[
        // A once-per-10-minutes `gh` read of external Issues and PRs, idle with no open numbered ask; GitHub has no change signal.
        "card_asks",
        // An external poll of CI runs on a fixed interval; CI has no change signal.
        "ci_tap",
        // External polls of GitHub, only while a hold is unfinished or a watched PR has a pending check or armed auto-merge; GitHub has no change signal here.
        "github_poll",
        "pr_watch",
        // A timer over the in-memory lease table, whose cost follows the live leases, not the store.
        "lease_tick",
        // A once-a-minute read of external Machines; a list revision already skips an unchanged read (OC8734b).
        "machines_list",
        // Already sleeps until the earliest due time; no tick over an unchanged store exists to drive.
        "program_status_due",
        // Wakes on a Bus event only and does nothing between events.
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
    //! CB8787g: each read the App repeats on a timer or an event costs the same at 100x the store.
    use serde_json::{Value, json};
    use std::time::{Duration, Instant};

    use crate::auto_tests::call;
    use crate::oc8734_tests::allocated;

    /// A read the App makes from an interval or a store subscription, `cb8787g_every_timed_app_read_has_a_guard`
    /// in `apps/desktop/src` holds the same names. `grows` is what the payload grows with and by how much the store scales it: 10x the Rail rows, 100x the Todos.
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
        ("agent.signal", None),
        ("todo.list", Some(("one Todo per row", 100))),
        (
            "todo.listHanded",
            Some(("one Hand-off per handed Todo", 100)),
        ),
        ("agent.made", None),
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

    /// RC8901j's ten reads, each answered under 50 ms at 100x the store.
    const APP_READS: &[&str] = &[
        "action.list",
        "api.list",
        "config.read",
        "link.read",
        "machine.list",
        "models.list",
        "pad.read",
        "panel.read",
        "phone.list",
        "terminal.read",
    ];

    /// Reads left out of `GUARDED`, each with why; a read method in neither fails
    /// `rc8901g_every_read_method_is_guarded`, and a reason starting "unmeasured" fails it too.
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
        ("pad.list", "payload grows by design: one row per Pad"),
        ("route.list", "payload grows by design: one row per Route"),
    ];

    /// HM8660: methods the `is_read` filter does not match and `GUARDED` leaves out, each with the
    /// `hm8660b_a_hot_read_answers_while_a_write_is_held` case that holds its 100 ms.
    const HELD: &[(&str, &str)] = &[
        ("pad.delete", "pad.delete"),
        ("message.reconcileWork", "message.reconcileWork"),
        ("agent.printedCommands", "agent.printedCommands"),
    ];

    /// The methods HM8660b holds, each of which must be in `GUARDED`, `EXEMPT` or `HELD`.
    const HM8660B: &[&str] = &[
        "rail.tree",
        "agent.signal",
        "agent.worktreeState",
        "agent.made",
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
                    contracts::extension::Element::Text { text: id.clone() },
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

    /// The bytes one answer allocates, per method, over a store of this size.
    async fn bytes(workstreams: usize, todos: usize) -> Vec<(u64, Duration)> {
        let (_dir, daemon, id, signal, terminal) = store(workstreams, todos).await;
        let daemon = std::sync::Arc::new(daemon);
        let mut sizes = Vec::new();
        for (method, _) in GUARDED {
            let params = match *method {
                "agent.worktreeState" => json!({"id": id}),
                "agent.signal" => signal.clone(),
                "agent.made" | "project.resources" => json!({"id": id}),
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
            let took = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
            let timed = took.clone();
            let bytes = tokio::task::spawn_blocking(move || {
                allocated(async move {
                    let began = Instant::now();
                    let reply = crate::tests::ask(&daemon, &request).await;
                    timed.store(
                        began.elapsed().as_micros() as u64,
                        std::sync::atomic::Ordering::Relaxed,
                    );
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
            let took = Duration::from_micros(took.load(std::sync::atomic::Ordering::Relaxed));
            sizes.push((bytes, took));
        }
        sizes
    }

    /// Daemon methods a hook event triggers that `GUARDED` leaves out, each with why and the test that guards it.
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
        for (((method, grows), (small, _)), (big, took)) in GUARDED.iter().zip(small).zip(big) {
            assert!(
                !APP_READS.contains(method) || took < Duration::from_millis(50),
                "{method} answered in {took:?} at 100x"
            );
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
