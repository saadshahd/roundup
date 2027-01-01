use crate::child_run;
use crate::left::{left_program, named};
use child_run::Run;
use rpc::Client;
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

fn git(dir: &Path, args: &[&str]) {
    let ok = std::process::Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

fn repository_failing_deletes(times: u32) -> impl FnOnce(&Path) {
    move |dir| {
        git(dir, &["init", "-q", "-b", "main"]);
        git(dir, &["add", "-A"]);
        git(dir, &["commit", "-q", "-m", "seed"]);
        let real = String::from_utf8(
            std::process::Command::new("which")
                .arg("git")
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap();
        let marker = dir.join("delete-fails");
        std::fs::write(&marker, times.to_string()).unwrap();
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let wrapper = dir.join("bin/git");
        std::fs::write(
            &wrapper,
            format!(
                "#!/bin/sh\n\
                 if [ \"$1 $2\" = \"worktree remove\" ]; then\n\
                 n=$(cat '{m}')\n\
                 if [ \"$n\" -gt 0 ]; then echo $((n-1)) > '{m}'; echo 'fake: cannot delete' >&2; exit 1; fi\n\
                 fi\n\
                 exec {real} \"$@\"\n",
                m = marker.display(),
                real = real.trim()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

async fn agent(run: &Run) -> Value {
    run.user
        .request("project.setWorktrees", json!({"on": true, "check": null}))
        .await
        .unwrap();
    let door = run
        .user
        .request(
            "rail.createWorkstream",
            json!({"name":"team","parent":null}),
        )
        .await
        .unwrap();
    let caller = Client::connect(&run.daemon.socket).await.unwrap();
    caller
        .request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":door["id"]}}),
        )
        .await
        .unwrap();
    caller
        .request(
            "agent.spawn",
            json!({"name":"builder","cwd":run.dir.path(),"role":"job"}),
        )
        .await
        .unwrap()
}

async fn on_rail(run: &Run, id: &str) -> bool {
    run.user
        .request("rail.tree", json!({}))
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n["id"] == json!(id))
}

async fn remove(run: &Run, id: &str, operation: &str) {
    run.user
        .request(
            "rail.removeSelection",
            json!({"ids":[id],"operation":operation,"worktree":"discard"}),
        )
        .await
        .unwrap();
}

async fn failure(
    events: &mut Client,
    operation: &str,
    within: Duration,
) -> Option<Vec<contracts::RemovalCause>> {
    tokio::time::timeout(within, async {
        while let Some(event) = events.next_event().await {
            if let contracts::EventData::RailRemovalFailed {
                operation: op,
                causes,
                ..
            } = event.data
                && op == operation
            {
                return Some(causes);
            }
        }
        None
    })
    .await
    .unwrap_or(None)
}

async fn until_off_rail(run: &Run, events: &mut Client, id: &str, folder: &Path) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while on_rail(run, id).await || folder.exists() {
            let _ = tokio::time::timeout(Duration::from_millis(50), events.next_event()).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{id} stays"));
}

async fn until(what: &str, mut seen: impl FnMut() -> bool) {
    let mut tick = tokio::time::interval(Duration::from_millis(5));
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            tick.tick().await;
            if seen() {
                return;
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{what}"));
}

async fn subscribed(run: &Run) -> Client {
    let events = Client::connect(&run.daemon.socket).await.unwrap();
    events.request("events.subscribe", json!({})).await.unwrap();
    events
}

#[tokio::test]
async fn rsr1a_a_save_that_fails_once_is_retried_and_the_row_stays_gone() {
    let run = Run::start_with(repository_failing_deletes(1)).await;
    let node = agent(&run).await;
    let id = node["id"].as_str().unwrap();
    let folder = Path::new(node["worktree"]["path"].as_str().unwrap()).to_owned();
    std::fs::write(folder.join("fresh.txt"), "untracked").unwrap();
    std::fs::write(folder.join(".gitignore"), "target\n").unwrap();
    std::fs::create_dir_all(folder.join("target")).unwrap();
    std::fs::write(folder.join("target/out"), "ignored").unwrap();
    let mut events = subscribed(&run).await;

    remove(&run, id, "rsr1a-1").await;
    assert!(!on_rail(&run, id).await);
    until_off_rail(&run, &mut events, id, &folder).await;
    assert_eq!(
        failure(&mut events, "rsr1a-1", Duration::from_millis(500)).await,
        None
    );
}

#[tokio::test]
async fn rsr1a_a_save_that_always_fails_keeps_the_folder_and_the_row_gone() {
    let run = Run::start_with(repository_failing_deletes(100)).await;
    let node = agent(&run).await;
    let id = node["id"].as_str().unwrap();
    let mut events = subscribed(&run).await;

    remove(&run, id, "rsr1a-2").await;
    assert!(!on_rail(&run, id).await);
    let causes = failure(&mut events, "rsr1a-2", Duration::from_secs(15))
        .await
        .unwrap();
    assert_eq!(causes.len(), 1);
    assert_eq!(causes[0].id, id);
    assert_eq!(causes[0].step, contracts::RemovalStep::Delete);
    assert!(
        causes[0].message.contains("fake: cannot delete"),
        "{causes:?}"
    );
    assert!(!on_rail(&run, id).await);
    assert_eq!(
        failure(&mut events, "rsr1a-2", Duration::from_secs(1)).await,
        None
    );
}

fn restart(run: &mut Run) {
    run.daemon.leave_survivors();
    let _ = run.daemon.child.kill();
    let _ = run.daemon.child.wait();
    let _ = std::fs::remove_file(&run.daemon.socket);
    run.daemon = child_run::launch(run.dir.path(), run.data.path());
}

#[tokio::test]
async fn rsr1a_a_restart_between_the_reply_and_the_last_step_finishes_it() {
    let mut run = Run::start_with(repository_failing_deletes(1000)).await;
    let node = agent(&run).await;
    let id = node["id"].as_str().unwrap().to_owned();
    let folder = Path::new(node["worktree"]["path"].as_str().unwrap()).to_owned();

    remove(&run, &id, "rsr1a-3").await;
    assert!(!on_rail(&run, &id).await);
    // Each try moves the folder aside and a failed one moves it back.
    let deletes_left = run.dir.path().join("delete-fails");
    until("a delete fails and the folder stays", || {
        std::fs::read_to_string(&deletes_left)
            .is_ok_and(|left| left.trim().parse().is_ok_and(|left: u32| left < 1000))
            && folder.exists()
    })
    .await;

    std::fs::write(&deletes_left, "0").unwrap();
    restart(&mut run);
    run.user = std::sync::Arc::new(Client::connect(&run.daemon.socket).await.unwrap());
    assert!(!on_rail(&run, &id).await);
    let mut events = subscribed(&run).await;
    until_off_rail(&run, &mut events, &id, &folder).await;
    assert_eq!(
        failure(&mut events, "rsr1a-3", Duration::from_millis(500)).await,
        None
    );
}

#[tokio::test]
async fn rsr1b_nothing_writes_in_the_folder_during_the_save() {
    let run = Run::start_with(|dir| {
        repository_failing_deletes(0)(dir);
        let log = dir.join("save-log");
        let wrapper = dir.join("bin/git");
        let real = std::fs::read_to_string(&wrapper).unwrap();
        let check = format!(
            "#!/bin/sh\n\
             if [ \"$1\" = add ] || [ \"$1\" = write-tree ]; then\n\
             for f in \"$(cat '{dir}/folder')\"/launches-*.jsonl; do [ -f \"$f\" ] || continue\n\
             echo checked >> '{log}'\n\
             for p in $(grep -o '\"pid\": [0-9]*' \"$f\" | grep -o '[0-9]*'); do\n\
             s=$(ps -o stat= -p $p 2>/dev/null); case \"$s\" in ''|Z*) ;; *) echo \"alive $p $s\" >> '{log}';; esac; done; done\n\
             fi\n",
            dir = dir.display(),
            log = log.display()
        );
        std::fs::write(&wrapper, real.replacen("#!/bin/sh\n", &check, 1)).unwrap();
    })
    .await;
    let node = agent(&run).await;
    let id = node["id"].as_str().unwrap();
    let folder = Path::new(node["worktree"]["path"].as_str().unwrap()).to_owned();
    std::fs::write(folder.join("fresh.txt"), "untracked").unwrap();
    std::fs::write(run.dir.path().join("folder"), folder.to_str().unwrap()).unwrap();
    // `agent.spawn` replies before the program has written the log the save check reads.
    let launches = folder.join(format!("launches-{id}.jsonl"));
    until("the program logs its launch", || {
        std::fs::read_to_string(&launches).is_ok_and(|log| log.ends_with('\n'))
    })
    .await;
    let mut events = subscribed(&run).await;

    remove(&run, id, "rsr1b-1").await;
    until_off_rail(&run, &mut events, id, &folder).await;

    let log = std::fs::read_to_string(run.dir.path().join("save-log")).unwrap();
    assert!(log.contains("checked"), "the save ran: {log:?}");
    assert!(
        !log.contains("alive"),
        "a program ran during the save: {log}"
    );
}

#[tokio::test]
async fn rsr1c_a_daemon_start_ends_programs_of_a_removed_agent_and_spares_a_railed_one() {
    let mut run = Run::start().await;
    let project = rupd::data::project_data(run.data.path(), run.dir.path()).unwrap();
    let gone = run.dir.path().join("2-roundup-61655.sock");
    let door = run
        .user
        .request(
            "rail.createWorkstream",
            json!({"name":"kept","parent":null}),
        )
        .await
        .unwrap();
    let railed_id = door["id"].as_str().unwrap().to_owned();
    let started = tempfile::tempdir().unwrap();
    let shell = named(run.dir.path(), "/bin/bash", "shell");
    let script = "export RUPD_SOCKET=\"$1\"; \
                  ROUNDUP_AGENT=4040 ROUNDUP_PROJECT_DATA=\"$2\" \"$3\" -c 'echo $$ >\"$0/orphan\"; sleep 600 & echo $! >\"$0/child\"; wait' \"$4\" & \
                  ROUNDUP_AGENT=\"$5\" ROUNDUP_PROJECT_DATA=\"$2\" \"$3\" -c 'echo $$ >\"$0/railed\"; sleep 600' \"$4\" & \
                  \"$3\" -c 'echo $$ >\"$0/unmarked\"; sleep 600' \"$4\" & wait";
    let _core = left_program(
        &named(run.dir.path(), "/bin/bash", "herdr-core"),
        &[
            "-c".as_ref(),
            script.as_ref(),
            "core".as_ref(),
            gone.as_os_str(),
            project.as_os_str(),
            shell.as_os_str(),
            started.path().as_os_str(),
            railed_id.as_ref(),
        ],
        &[],
    );
    let pid = |name: &'static str| {
        let path = started.path().join(name);
        async move {
            let mut tick = tokio::time::interval(Duration::from_millis(20));
            tokio::time::timeout(Duration::from_secs(10), async {
                loop {
                    tick.tick().await;
                    if let Ok(text) = std::fs::read_to_string(&path)
                        && let Ok(pid) = text.trim().parse()
                    {
                        return crate::left::Left(pid);
                    }
                }
            })
            .await
            .unwrap_or_else(|_| panic!("{name} starts"))
        }
    };
    let (orphan, child, railed, unmarked) = (
        pid("orphan").await,
        pid("child").await,
        pid("railed").await,
        pid("unmarked").await,
    );
    assert!(orphan.runs() && child.runs() && railed.runs() && unmarked.runs());

    restart(&mut run);
    tokio::time::timeout(Duration::from_secs(30), async {
        let mut tick = tokio::time::interval(Duration::from_millis(50));
        while orphan.runs() || child.runs() {
            tick.tick().await;
        }
    })
    .await
    .expect("the Daemon ends the removed Agent's program and its child");
    assert!(railed.runs(), "a program whose Agent is on the Rail stays");
    assert!(unmarked.runs(), "a program the Daemon did not start stays");
}
