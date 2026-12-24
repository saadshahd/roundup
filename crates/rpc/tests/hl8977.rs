#![allow(clippy::unwrap_used)]

use std::cell::RefCell;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use rpc::helper::Registry;
use wait_timeout::ChildExt;

fn sleeper() -> Child {
    Command::new("sleep")
        .arg("60")
        .stdout(Stdio::null())
        .spawn()
        .unwrap()
}

fn gone(child: &mut Child, within: Duration) -> bool {
    child.wait_timeout(within).unwrap().is_some()
}

fn end(mut child: Child) {
    drop(child.kill());
    drop(child.wait());
}

#[test]
fn hl8977a_a_second_user_shares_one_helper() {
    let dir = tempfile::tempdir().unwrap();
    let registry = Registry::new(dir.path());
    let helper = sleeper();
    let first = registry.start("p", 1, || Ok(helper.id())).unwrap();
    let second = registry
        .start("p", 2, || panic!("a second helper started"))
        .unwrap();
    assert_eq!(first, second);
    let record = std::fs::read_to_string(dir.path().join("p")).unwrap();
    assert_eq!(record, format!("{}\n1\n2", helper.id()));
    end(helper);
}

#[test]
fn hl8977b_a_helper_ends_within_5_s_of_its_last_user() {
    let dir = tempfile::tempdir().unwrap();
    let registry = Registry::new(dir.path());
    let mut user = sleeper();
    let mut helper = sleeper();
    registry.start("p", user.id(), || Ok(helper.id())).unwrap();
    end_user(&mut user);
    assert_eq!(registry.sweep(|_| {}), 1);
    assert!(gone(&mut helper, Duration::from_secs(5)));
}

fn end_user(user: &mut Child) {
    drop(user.kill());
    drop(user.wait());
}

#[test]
fn hl8977b_a_helper_in_use_by_another_process_keeps_running() {
    let dir = tempfile::tempdir().unwrap();
    let registry = Registry::new(dir.path());
    let mut gone_user = sleeper();
    let other = sleeper();
    let mut helper = sleeper();
    registry
        .start("p", gone_user.id(), || Ok(helper.id()))
        .unwrap();
    registry.start("p", other.id(), || unreachable!()).unwrap();
    end_user(&mut gone_user);
    assert_eq!(registry.sweep(|_| {}), 0);
    assert!(!gone(&mut helper, Duration::from_millis(300)));
    end(helper);
    end(other);
}

#[test]
fn hl8977b_a_helper_ignoring_term_is_killed_after_2_s() {
    let dir = tempfile::tempdir().unwrap();
    let registry = Registry::new(dir.path());
    let mut helper = Command::new("sh")
        .args(["-c", "trap '' TERM; while :; do sleep 1; done"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(300));
    registry
        .start("p", 999_999_999, || Ok(helper.id()))
        .unwrap();
    let began = Instant::now();
    assert_eq!(registry.sweep(|_| {}), 1);
    assert!(began.elapsed() >= Duration::from_secs(2));
    assert!(gone(&mut helper, Duration::from_secs(5)));
}

#[test]
fn hl8977b_one_info_line_names_the_count() {
    let dir = tempfile::tempdir().unwrap();
    let registry = Registry::new(dir.path());
    let mut helpers = vec![sleeper(), sleeper()];
    for (key, helper) in ["a", "b"].into_iter().zip(&helpers) {
        registry
            .start(key, 999_999_999, || Ok(helper.id()))
            .unwrap();
    }
    let lines = RefCell::new(Vec::new());
    registry.sweep(|line| lines.borrow_mut().push(line.to_owned()));
    assert_eq!(lines.into_inner(), ["info: ended 2 helper(s) with no user"]);
    for helper in &mut helpers {
        assert!(gone(helper, Duration::from_secs(5)));
    }
}

#[test]
fn hl8977c_dns_sd_starts_through_the_registry_and_a_core_never_does() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let starts = [
        ("\"dns-sd\",", true),
        ("Conn::spawn(", false),
        (concat!("connect_", "local("), false),
    ];
    let mut bad = Vec::new();
    for krate in ["terminal", "rupd"] {
        let mut stack = vec![root.join(krate).join("src")];
        while let Some(dir) = stack.pop() {
            for path in std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()) {
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                if path.extension().is_none_or(|e| e != "rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                let lines: Vec<&str> = text
                    .lines()
                    .take_while(|l| !l.contains("#[cfg(test)]"))
                    .collect();
                for (n, line) in lines.iter().enumerate() {
                    let Some((_, helper)) = starts.iter().find(|(start, _)| line.contains(start))
                    else {
                        continue;
                    };
                    let is_fn = |l: &&str| {
                        l.trim_start().contains("fn ") && l.trim_end().ends_with('{')
                            || l.trim_end().ends_with("-> Result<Self> {")
                    };
                    let from = lines[..n].iter().rposition(&is_fn).unwrap_or(0);
                    let to = lines[n + 1..]
                        .iter()
                        .position(is_fn)
                        .map_or(lines.len(), |p| n + 1 + p);
                    let owner = &lines[from..to];
                    if owner.iter().any(|l| l.contains("registry.start(")) != *helper {
                        bad.push(format!("{}:{}", path.display(), n + 1));
                    }
                }
            }
        }
    }
    assert!(
        bad.is_empty(),
        "a helper outside the registry, or a core in it: {bad:?}"
    );
}
