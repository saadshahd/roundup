use super::*;
use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

struct Fixture {
    dir: tempfile::TempDir,
    tools: tempfile::TempDir,
    git: Git,
}

fn fixture(pause: &str) -> Fixture {
    let tools = tempfile::tempdir().unwrap();
    let real = String::from_utf8(
        rpc::busy::command("which")
            .arg("git")
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let wrapper = tools.path().join("git");
    let log = tools.path().join("log");
    let hold = tools.path().join("hold");
    std::fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\ncase \"$1 $2\" in\n\"worktree remove\"|\"branch \"*)\n\
             echo start >> {log}\n[ -p {started} ] && echo > {started}\nwhile [ -e {hold} ]; do sleep 0.05; done\nsleep {pause}\n\
             {real} \"$@\"; code=$?\necho end >> {log}\nexit $code;;\nesac\nexec {real} \"$@\"\n",
            log = log.display(),
            started = tools.path().join("started").display(),
            hold = hold.display(),
            real = real.trim(),
        ),
    )
    .unwrap();
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut path = std::ffi::OsString::from(tools.path());
    path.push(":");
    path.push(std::env::var_os("PATH").unwrap());
    let dir = tempfile::tempdir().unwrap();
    let git = Git::with_path(path);
    for args in [
        vec!["init", "-q", "-b", "main"],
        vec!["config", "user.email", "ia@example.com"],
        vec!["config", "user.name", "IA"],
        vec!["commit", "-q", "--allow-empty", "-m", "IA"],
    ] {
        git.run(dir.path(), &args).unwrap();
    }
    Fixture { dir, tools, git }
}

fn worktree(f: &Fixture, id: &str) -> Worktree {
    let plan = f.git.plan(f.dir.path(), id).unwrap();
    f.git.provision(f.dir.path(), &plan).unwrap()
}

#[test]
fn ia8643a_a_status_read_answers_while_a_removal_holds() {
    let f = fixture("0");
    let (gone, other) = (worktree(&f, "gone"), worktree(&f, "other"));
    let idle = f.git.bounded().state(f.dir.path(), &other).unwrap();
    let hold = f.tools.path().join("hold");
    std::fs::write(&hold, "").unwrap();
    let started = f.tools.path().join("started");
    assert!(
        rpc::busy::command("mkfifo")
            .arg(&started)
            .status()
            .unwrap()
            .success()
    );
    let removing = {
        let (git, project) = (f.git.bounded(), f.dir.path().to_owned());
        crate::lane::thread("test", move || git.remove_landed(&project, &gone)).unwrap()
    };
    std::fs::read_to_string(&started).unwrap();
    let state = f.git.bounded().state(f.dir.path(), &other).unwrap();
    let log = std::fs::read_to_string(f.tools.path().join("log")).unwrap();
    assert_eq!(log.lines().collect::<Vec<_>>(), ["start"]);
    assert_eq!(
        (state.ahead, state.behind, state.dirty),
        (idle.ahead, idle.behind, idle.dirty)
    );
    std::fs::remove_file(&hold).unwrap();
    removing.join().unwrap().unwrap();
}

#[test]
fn ia8643a_two_writes_still_run_in_turn() {
    let f = fixture("0.3");
    let writers: Vec<_> = ["one", "two"]
        .into_iter()
        .map(|name| {
            let (git, project) = (f.git.clone(), f.dir.path().to_owned());
            crate::lane::thread("test", move || {
                git.run(&project, &["branch", name]).unwrap()
            })
            .unwrap()
        })
        .collect();
    for writer in writers {
        writer.join().unwrap();
    }
    let log = std::fs::read_to_string(f.tools.path().join("log")).unwrap();
    assert_eq!(
        log.lines().collect::<Vec<_>>(),
        ["start", "end", "start", "end"]
    );
}

#[test]
fn ia8643b_a_queued_removal_spends_its_bound_only_while_it_runs() {
    let f = fixture("0.5");
    let git = f.git.clone().with_bound(Duration::from_secs(2));
    let worktrees: Vec<_> = (0..10).map(|n| worktree(&f, &format!("w{n}"))).collect();
    let failed = Arc::new(AtomicBool::new(false));
    let removals: Vec<_> = worktrees
        .into_iter()
        .map(|worktree| {
            let (git, project, failed) = (git.bounded(), f.dir.path().to_owned(), failed.clone());
            crate::lane::thread("test", move || {
                if git.remove_landed(&project, &worktree).is_err() {
                    failed.store(true, Ordering::SeqCst);
                }
                worktree
            })
            .unwrap()
        })
        .collect();
    for removal in removals {
        let worktree = removal.join().unwrap();
        assert!(!worktree.path.exists());
    }
    assert!(!failed.load(Ordering::SeqCst));
    let log = std::fs::read_to_string(f.tools.path().join("log")).unwrap();
    let lines = log.lines().collect::<Vec<_>>();
    assert!(lines.len() >= 20 && lines.len() % 2 == 0);
    assert!(lines.chunks(2).all(|turn| turn == ["start", "end"]));
}

#[test]
fn ia8643e_ten_large_worktrees_are_gone_within_ten_seconds() {
    let f = fixture("0.5");
    std::fs::write(f.dir.path().join(".git/info/exclude"), "target\n").unwrap();
    let worktrees: Vec<_> = (0..10).map(|n| worktree(&f, &format!("big{n}"))).collect();
    for worktree in &worktrees {
        let target = worktree.path.join("target");
        std::fs::create_dir_all(&target).unwrap();
        for n in 0..15 {
            std::fs::File::create(target.join(format!("blob{n}")))
                .unwrap()
                .set_len(100 << 20)
                .unwrap();
        }
    }
    let started = Instant::now();
    let removals: Vec<_> = worktrees
        .into_iter()
        .map(|worktree| {
            let (git, project) = (f.git.bounded(), f.dir.path().to_owned());
            crate::lane::thread("test", move || {
                let aside = git
                    .remove_aside(&project, &worktree, false)
                    .unwrap()
                    .unwrap();
                assert!(!worktree.path.exists());
                aside
            })
            .unwrap()
        })
        .collect();
    let asides: Vec<_> = removals.into_iter().map(|r| r.join().unwrap()).collect();
    assert!(started.elapsed() < Duration::from_secs(10));
    for aside in asides {
        delete_aside(&aside).unwrap();
        assert!(!aside.exists());
    }
    let left = f.git.run(f.dir.path(), &["branch", "--list"]).unwrap();
    assert!(!left.contains("big"), "{left}");
}
