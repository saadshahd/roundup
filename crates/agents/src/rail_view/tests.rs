use std::sync::Arc;

use crate::Slot;
use crate::agent::Runs;
use crate::tests::*;

const CONVERSATION: &str = "11111111-1111-1111-1111-111111111111";

fn saved_transcript(
    dir: &tempfile::TempDir,
    shared: &crate::Shared,
    id: &str,
) -> (std::path::PathBuf, std::path::PathBuf) {
    let cwd = dir.path().canonicalize().unwrap();
    let key: String = cwd
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let path = dir
        .path()
        .join("projects")
        .join(key)
        .join(format!("{CONVERSATION}.jsonl"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "{}\n").unwrap();
    shared
        .rail()
        .save_conversation(
            crate::rail::agent_id(id).unwrap(),
            CONVERSATION,
            &cwd.to_string_lossy(),
        )
        .unwrap();
    (path, cwd)
}

#[test]
fn a2681a_stopping_attempt_hides_parts() {
    let (dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let id = running_agent(&shared, None);
    let (_, cwd) = saved_transcript(&dir, &shared, &id);
    if let Some(Slot::Running(run)) = shared.runs().slot_mut(&id) {
        run.exit();
    }
    shared.read_transcript(&id, CONVERSATION, &cwd);
    assert!(
        shared.node(&id).unwrap().overview().is_some(),
        "fixture must have visible parts before stopping"
    );
    if let Some(Slot::Running(run)) = shared.runs().slot_mut(&id) {
        run.begin_closing();
    }
    assert!(shared.node(&id).unwrap().overview().is_none());
}

#[test]
fn dc9841a_a_changed_transcript_updates_the_door_row_and_the_rail_reads_it() {
    let (dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let id = running_agent(&shared, None);
    let (path, cwd) = saved_transcript(&dir, &shared, &id);
    if let Some(Slot::Running(run)) = shared.runs().slot_mut(&id) {
        run.exit();
    }
    assert!(shared.read_transcript(&id, CONVERSATION, &cwd));
    let row = |shared: &crate::Shared| {
        let runs = shared.runs();
        let agent = runs.agent(&id).unwrap();
        agent
            .facts
            .transcript
            .as_ref()
            .unwrap()
            .read
            .overview()
            .cloned()
    };
    let parsed = shared.rail_view.launcher.overview_bytes_parsed();
    let line = "{\"type\":\"assistant\",\"message\":{\"usage\":{\"input_tokens\":4242}}}\n";
    let mut file = std::fs::OpenOptions::new().append(true).open(path).unwrap();
    std::io::Write::write_all(&mut file, line.as_bytes()).unwrap();
    assert!(shared.read_transcript(&id, CONVERSATION, &cwd));
    assert_eq!(
        shared.rail_view.launcher.overview_bytes_parsed() - parsed,
        line.len() as u64
    );
    assert_eq!(row(&shared).unwrap().used, Some(4242));
    assert_eq!(shared.node(&id).unwrap().overview().cloned(), row(&shared));
}

#[test]
fn u5151d_a_failed_resume_reads_as_a_user_action() {
    let [wait, stop] = [true, false].map(super::resume_cleanup_label);
    assert!(wait.contains("wait") && stop.contains("stop"));
    for label in [wait, stop] {
        assert!(label.ends_with("resume again") && !label.contains("cleanup"));
    }
}

fn refused_first_prompt(shared: &crate::Shared) -> (String, String) {
    let mut rail = shared.rail();
    let node = rail
        .insert_agent(crate::rail::NewAgent {
            name: "refused",
            work: Some(&contracts::agent::Order::work("build it")),
            visibility: contracts::agent::RailVisibility::Shown,
            role: Some(contracts::agent::SpawnRole::Job),
            ..Default::default()
        })
        .unwrap();
    let agent = crate::rail::agent_id(&node.id).unwrap();
    let attempt = rail.allocate_attempt(agent).unwrap();
    let revision = rail.order_revision(agent).unwrap().unwrap();
    let delivery = rail
        .prepare_instruction(&revision, &attempt, "build it", true)
        .unwrap();
    rail.refuse_instruction(&delivery, "the session refused it")
        .unwrap();
    (node.base.id, delivery)
}

#[test]
fn ms1_a_second_rail_tree_does_not_rerun_undelivered_prompts() {
    let (dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let (id, _) = refused_first_prompt(&shared);
    let first = shared.undelivered_prompts();
    assert_eq!(
        first.get(&id).map(String::as_str),
        Some("the session refused it")
    );
    rusqlite::Connection::open(dir.path().join("agents.db"))
        .unwrap()
        .execute(
            "UPDATE instruction_deliveries SET state='submitted', cause=NULL",
            [],
        )
        .unwrap();
    assert_eq!(shared.undelivered_prompts(), first, "read from memory");
}

#[test]
fn ms1_prepare_instruction_drops_the_superseded_refused_prompt() {
    let (_dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let (id, _) = refused_first_prompt(&shared);
    assert!(shared.undelivered_prompts().contains_key(&id));
    let mut rail = shared.rail();
    let agent = crate::rail::agent_id(&id).unwrap();
    let attempt = rail.allocate_attempt(agent).unwrap();
    let revision = rail.order_revision(agent).unwrap().unwrap();
    rail.prepare_instruction(&revision, &attempt, "again", false)
        .unwrap();
    drop(rail);
    assert!(shared.undelivered_prompts().is_empty());
}

fn fresh_matches_the_view(shared: &crate::Shared) {
    let view = shared.view();
    let rail = shared.rail.lock().unwrap();
    let runs = super::published::RunSnapshot::all(&shared.runs.lock().unwrap());
    let moved = shared
        .rail_view
        .moved
        .load(std::sync::atomic::Ordering::SeqCst);
    let fresh = shared.build_view(&rail, rail.revision().ok(), moved, &runs, Some(&view));
    let (mut kept, mut built) = (view.programs.clone(), fresh.programs.clone());
    kept.sort();
    built.sort();
    assert_eq!(kept, built);
    assert_eq!(
        serde_json::to_value(&view.tree).unwrap(),
        serde_json::to_value(&fresh.tree).unwrap()
    );
    assert_eq!(view.undelivered, fresh.undelivered);
    assert_eq!(view.revision, fresh.revision);
}

fn end_run(shared: &crate::Shared, id: &str) {
    if let Some(Slot::Running(run)) = shared.runs().slot_mut(id) {
        run.exit();
    }
}

fn remove_agent(shared: &crate::Shared, id: &str) {
    shared.runs().forget(id);
    shared
        .rail()
        .remove(crate::rail::agent_id(id).unwrap())
        .unwrap();
}

#[test]
fn pv11667b_readers_answer_while_runs_is_held() {
    let (dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    running_agent(&shared, None);
    refused_first_prompt(&shared);
    let agents = owner_agents(Arc::clone(&shared), dir.path());
    let before = (
        shared.tree().unwrap().len(),
        shared.revision(),
        shared.undelivered_prompts(),
    );
    let (locked, holding) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel::<()>();
    let holder = std::thread::Builder::new()
        .spawn({
            let shared = Arc::clone(&shared);
            move || {
                let _runs = shared.runs();
                locked.send(()).unwrap();
                released.recv().unwrap();
            }
        })
        .unwrap();
    holding.recv().unwrap();
    type Read<'a> = Box<dyn Fn() -> bool + 'a>;
    let reads: [(&str, Read); 4] = [
        (
            "agent_of_peer",
            Box::new(|| agents.agent_of_peer(std::process::id()).is_none()),
        ),
        (
            "running_programs",
            Box::new(|| agents.running_programs().is_empty()),
        ),
        (
            "agent.tree",
            Box::new(|| shared.tree().unwrap().len() == before.0),
        ),
        ("revision", Box::new(|| shared.revision() == before.1)),
    ];
    let locks = agents.locks();
    let before_reads = locks.in_use();
    for (name, read) in &reads {
        assert!(read(), "{name} reads the published view");
        let now = locks.in_use();
        assert_eq!(
            now[1].taken, before_reads[1].taken,
            "{name} takes no runs lock"
        );
        assert!(
            now.iter().all(|lock| lock.waiting == 0),
            "{name} waits on no lock"
        );
    }
    assert_eq!(shared.undelivered_prompts(), before.2);
    release.send(()).unwrap();
    holder.join().unwrap();
}

#[test]
fn pv11667c_a_write_is_visible_in_its_own_reply() {
    let (_dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    shared.view();
    let started = running_agent(&shared, None);
    fresh_matches_the_view(&shared);
    assert!(
        serde_json::to_string(&shared.tree().unwrap())
            .unwrap()
            .contains(&started)
    );
    end_run(&shared, &started);
    fresh_matches_the_view(&shared);
    remove_agent(&shared, &started);
    fresh_matches_the_view(&shared);
    assert!(
        !serde_json::to_string(&shared.tree().unwrap())
            .unwrap()
            .contains(&format!("\"id\":\"{started}\""))
    );
    let (refused, delivery) = refused_first_prompt(&shared);
    fresh_matches_the_view(&shared);
    assert!(shared.undelivered_prompts().contains_key(&refused));
    shared
        .rail()
        .instruction_state(&delivery, contracts::agent::InstructionState::Submitted)
        .unwrap();
    fresh_matches_the_view(&shared);
    assert!(!shared.undelivered_prompts().contains_key(&refused));
}

#[test]
fn pv11667c_a_write_through_a_shared_rail_guard_is_published() {
    let (_dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let id = running_agent(&shared, None);
    shared.view();
    let agent = crate::rail::agent_id(&id).unwrap();
    for visibility in [
        contracts::agent::RailVisibility::Internal,
        contracts::agent::RailVisibility::Shown,
    ] {
        assert!(shared.rail().set_visibility(agent, visibility).unwrap());
        fresh_matches_the_view(&shared);
    }
}

#[test]
fn pv11667c_an_inbox_check_is_published() {
    let (_dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let id = running_agent(&shared, None);
    shared.view();
    shared.keep_inbox(&id, contracts::agent::Inbox::Mismatch);
    fresh_matches_the_view(&shared);
}

#[tokio::test]
async fn b56_the_idle_before_the_first_turn_reads_as_working_until_a_turn_ends() {
    use contracts::Kind;
    let (dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let id = running_agent(&shared, None);
    let agents = crate::Agents {
        shared: Arc::clone(&shared),
        dir: dir.path().to_owned(),
        launcher: shared.rail_view.launcher.clone(),
        forked: false,
        misconfigured: false,
        choose_gate: Default::default(),
    };
    let kinds_after = async |observations: Vec<crate::Observation>| {
        if let Some(Slot::Running(run)) = shared.runs().slot_mut(&id) {
            run.first_mut().set_pending(true);
            for observation in observations {
                run.observe(observation);
            }
        }
        let digest = shared.settled_tree().unwrap().remove(0);
        let rail = shared.tree().unwrap().remove(0);
        [
            digest.status().unwrap().kind,
            agents.status_of(&id).await.unwrap().kind,
            rail.status().unwrap().kind,
        ]
    };
    let hook = |event: &str| {
        crate::Observation::Signal(serde_json::json!({ "hook_event_name": event, "prompt": "go" }))
    };
    assert_eq!(
        kinds_after(vec![crate::Observation::Silent]).await,
        [Kind::Working, Kind::Working, Kind::Idle]
    );
    assert_eq!(
        kinds_after(vec![hook("UserPromptSubmit"), hook("Stop")]).await,
        [Kind::Idle; 3]
    );
}

#[test]
fn pv11667c_a_settled_read_waits_for_a_view_still_being_built() {
    let (_dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    shared.settle();
    let runs = shared.runs.lock().unwrap();
    shared.rail_view.touch();
    let (read, reads) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(|| shared.settle());
        while shared.rail_view.locks.in_use()[1].waiting == 0 {
            std::thread::yield_now();
        }
        scope.spawn(|| {
            shared.settled_tree().unwrap();
            read.send(()).unwrap();
        });
        assert!(
            reads
                .recv_timeout(std::time::Duration::from_millis(100))
                .is_err()
        );
        drop(runs);
        reads
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
    });
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig { cases: 16, ..Default::default() })]
    #[test]
    fn pv11667d_the_view_equals_a_fresh_build_after_any_command_order(
        order in proptest::collection::vec((0usize..5, 0usize..4), 1..10)
    ) {
        let (_dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
        let mut live: Vec<String> = Vec::new();
        let mut deliveries: Vec<String> = Vec::new();
        for (command, which) in order {
            match command {
                0 => live.push(running_agent(&shared, None)),
                1 => {
                    if let Some(id) = live.get(which % live.len().max(1)) {
                        end_run(&shared, id);
                    }
                }
                2 => {
                    if !live.is_empty() {
                        let id = live.remove(which % live.len());
                        remove_agent(&shared, &id);
                    }
                }
                3 => deliveries.push(refused_first_prompt(&shared).1),
                _ => {
                    if let Some(delivery) = deliveries.get(which % deliveries.len().max(1)) {
                        shared
                            .rail()
                            .instruction_state(delivery, contracts::agent::InstructionState::Submitted)
                            .unwrap();
                    }
                }
            }
            fresh_matches_the_view(&shared);
        }
    }
}

#[test]
fn pv11667c_a_status_event_leaves_after_the_view_holds_its_status() {
    let (_dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let id = running_agent(&shared, None);
    if let Some(Slot::Running(run)) = shared.runs().slot_mut(&id) {
        run.observe(crate::Observation::Silent);
    }
    let shown = || shared.tree().unwrap()[0].status().unwrap().clone();
    let before = shown();
    let mut events = shared.bus.subscribe();
    let rail = shared.rail();
    shared.set_changed_waits(&[(id.clone(), Some(4))]);
    assert_eq!(shown(), before);
    assert!(events.try_recv().is_err());
    drop(rail);
    let contracts::EventData::AgentStatus(event) = events.try_recv().unwrap().data else {
        panic!("the wait is announced as a Status");
    };
    assert_ne!(event.status, before);
    assert_eq!(event.status, shown());
}

#[test]
fn rwe1_a_rail_changed_leaves_after_the_view_holds_the_waits_it_announces() {
    let (_dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let Ok(mut alone) = Arc::try_unwrap(shared) else {
        panic!("a second holder of Shared");
    };
    let shared = Arc::new_cyclic(|me| {
        alone.me = me.clone();
        alone
    });
    let id = running_agent(&shared, None);
    shared.hold_rail_changes();
    let waits = || shared.tree().unwrap()[0].door().unwrap().waits.len();
    assert_eq!(waits(), 0);
    let wake = crate::waits::wake(1, "beta", 0, 0);
    let senders: [&dyn Fn(); 2] = [
        &|| {
            shared.set_listed_waits(std::collections::HashMap::from([(
                id.clone(),
                vec![wake.clone()],
            )]))
        },
        &|| {
            shared
                .bus
                .emit(contracts::Actor::user(), contracts::EventData::RailChanged)
        },
    ];
    let mut events = shared.bus.subscribe();
    let rail = shared.rail();
    for send in senders {
        send();
    }
    assert_eq!(waits(), 0);
    assert!(events.try_recv().is_err(), "sent before the tree lists it");
    drop(rail);
    for _ in 0..2 {
        let event = events.try_recv().unwrap().data;
        assert!(matches!(event, contracts::EventData::RailChanged));
        assert_eq!(waits(), 1);
    }
}

#[test]
fn pv11667c_a_write_that_finds_a_lock_taken_is_still_published() {
    let (_dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let id = running_agent(&shared, None);
    let round = std::sync::Barrier::new(4);
    std::thread::scope(|scope| {
        for writer in 0..3 {
            let (round, shared, id) = (&round, &shared, &id);
            scope.spawn(move || {
                for _ in 0..2000 {
                    round.wait();
                    if writer == 0 {
                        shared.settle();
                    } else {
                        assert!(shared.runs().slot_mut(id).is_some());
                    }
                    round.wait();
                }
            });
        }
        let behind = (0..2000)
            .filter(|_| {
                round.wait();
                round.wait();
                shared.rail_view.behind()
            })
            .count();
        assert_eq!(behind, 0);
    });
}

#[test]
fn st4_a_process_launched_for_a_starting_agent_is_that_agents() {
    const CHILD: &str = "ST4_LAUNCHED_CHILD";
    if std::env::var_os(CHILD).is_some() {
        use std::io::Write;
        writeln!(std::io::stdout(), "{CHILD}").unwrap();
        std::io::stdout().flush().unwrap();
        std::io::read_to_string(std::io::stdin()).unwrap();
        return;
    }
    let (dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let id = running_agent(&shared, None);
    shared.mark_starting(&id, contracts::agent::Ordinal::first());
    let agents = owner_agents(Arc::clone(&shared), dir.path());
    let mut launched = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "rail_view::tests::st4_a_process_launched_for_a_starting_agent_is_that_agents",
        ])
        .env(CHILD, "1")
        .env("ROUNDUP_AGENT", &id)
        .env(crate::guard::marks::PROJECT_DATA, dir.path())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut reports = std::io::BufReader::new(launched.stdout.take().unwrap());
    loop {
        let mut line = String::new();
        assert_ne!(
            std::io::BufRead::read_line(&mut reports, &mut line).unwrap(),
            0,
            "the child exited before it reported"
        );
        if line.trim() == CHILD {
            break;
        }
    }
    let starting = agents.agent_of_peer(launched.id());
    shared.runs().forget(&id);
    let gone = agents.agent_of_peer(launched.id());
    drop(launched.stdin.take());
    assert!(launched.wait().unwrap().success());
    assert_eq!(starting.as_deref(), Some(id.as_str()));
    assert_eq!(gone, starting);
}

#[test]
fn unchanged_transcript_read_does_not_dirty_rail_view() {
    let (dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let id = running_agent(&shared, None);
    let (_path, cwd) = saved_transcript(&dir, &shared, &id);
    if let Some(Slot::Running(run)) = shared.runs().slot_mut(&id) {
        run.exit();
    }
    assert!(shared.read_transcript(&id, CONVERSATION, &cwd));
    shared.settle();
    assert!(!shared.rail_view.behind());

    let _rail = shared.rail.lock().unwrap();
    assert!(!shared.read_transcript(&id, CONVERSATION, &cwd));
    assert!(!shared.rail_view.behind());
}

#[test]
fn pv11667e_a_change_during_a_view_build_waits_for_the_next_view() {
    let (_dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let id = running_agent(&shared, None);
    shared.settle();
    let name = |view: &super::published::RailView| {
        let tree = view.tree.as_ref().unwrap();
        let node = tree.iter().find(|node| node.base.id == id).unwrap();
        node.base.name.clone()
    };
    let named = name(&shared.view());
    let hold = || {
        let (entered, entry) = std::sync::mpsc::channel();
        let (release, released) = std::sync::mpsc::channel::<()>();
        *shared.rail_view.build_hold.lock().unwrap() = Some(Box::new(move || {
            entered.send(()).unwrap();
            released.recv().unwrap();
        }));
        (entry, release)
    };
    let wait = std::time::Duration::from_secs(5);

    let (entry, release) = hold();
    shared.rail_view.touch();
    let locked_at = shared.rail.lock().unwrap().revision().unwrap()
        + shared
            .rail_view
            .moved
            .load(std::sync::atomic::Ordering::SeqCst);
    let first = std::thread::scope(|scope| {
        let publisher = scope.spawn(|| shared.settle());
        entry.recv_timeout(wait).unwrap();
        assert!(shared.rail.try_lock().is_ok(), "the build holds the Rail");
        assert!(shared.runs.try_lock().is_ok(), "the build holds runs");
        shared
            .rail()
            .rename(crate::rail::agent_id(&id).unwrap(), "renamed-mid-build")
            .unwrap();

        let (next_entry, next_release) = hold();
        release.send(()).unwrap();
        next_entry.recv_timeout(wait).unwrap();
        let first = shared.view();
        next_release.send(()).unwrap();
        publisher.join().unwrap();
        first
    });

    assert_eq!(first.revision, Some(locked_at));
    assert_eq!(name(&first), named);
    assert_eq!(name(&shared.view()), "renamed-mid-build");
    assert!(shared.view().revision > first.revision);
}

#[test]
fn pv11667e_a_publish_never_waits_for_runs_and_loses_no_wake() {
    let (done, finished) = std::sync::mpsc::channel();
    let publisher = crate::lane::thread("test", move || {
        let (_dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
        let id = running_agent(&shared, None);
        let status = |kind: contracts::Kind| contracts::Status {
            kind,
            label: "working".into(),
            finished: String::new(),
            since: 0,
            waiting: None,
        };
        let event = match shared.runs().slot_mut(&id) {
            Some(Slot::Running(run)) => {
                run.observe(crate::Observation::Silent);
                run.status_event(&id, status(contracts::Kind::Working))
                    .unwrap()
            }
            _ => panic!("expected a running Agent"),
        };
        let crate::EventData::AgentStatus(event) = event else {
            panic!("expected an AgentStatus event");
        };
        shared
            .rail()
            .set_settled(&[crate::rail::agent_id(&id).unwrap()], true)
            .unwrap();
        shared.settle();
        let mut events = shared.bus.subscribe();

        let runs = shared.runs();
        shared
            .rail_view
            .wakes
            .note(&event, || Some(contracts::Kind::Idle));
        shared.rail_view.touch();
        // Dropping the Rail publishes, on the thread that holds `runs`.
        drop(shared.rail());
        drop(runs);

        let mut changed = false;
        while let Ok(envelope) = events.try_recv() {
            changed |= matches!(envelope.data, crate::EventData::RailChanged);
        }
        done.send(changed).unwrap();
    })
    .unwrap();
    let changed = finished
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("a publish waited for runs");
    publisher.join().unwrap();
    assert!(changed, "the wake was lost");
}
