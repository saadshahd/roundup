#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use sim::{Action, Config, Event, Plan, World, faults, isolate, when};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::process::Command;
use std::time::Duration;

#[allow(dead_code)]
#[path = "../../rupd/tests/support/isolate.rs"]
mod rupd_isolate;

const START: Duration = Duration::from_mins(2);
const ASK: &[u8] = b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"daemon.methods\",\"params\":{}}\n";

fn rupd() -> String {
    let built = || {
        let program = std::env::current_exe().unwrap();
        let mut above = program.ancestors().map(|above| above.join("rupd"));
        above.find(|path| path.is_file())
    };
    std::env::var_os("SIM_RUPD")
        .map(Into::into)
        .or_else(built)
        .expect("rupd above this program: build it with `cargo build -p rupd`, or set SIM_RUPD")
        .into_os_string()
        .into_string()
        .unwrap()
}

fn printed(world: &World) -> String {
    let mut logs: Vec<_> = std::fs::read_dir(world.logs())
        .unwrap()
        .map(|log| log.unwrap().path())
        .collect();
    logs.sort();
    logs.iter()
        .map(|log| String::from_utf8_lossy(&std::fs::read(log).unwrap()).into_owned())
        .collect::<Vec<_>>()
        .join("--\n")
}

fn project(config: &Config) -> World {
    let mut world = World::new(config);
    world.faults().target("rupd");
    let project = world.root().join("home/project");
    let git = world
        .spawn("git", &["init", "-q", project.to_str().unwrap()], &[])
        .unwrap();
    assert_eq!(
        world.run_until(None),
        Event::Exit {
            pid: git.pid,
            status: 0
        },
        "{}",
        printed(&world)
    );
    world.sync().unwrap();
    world
}

fn start(world: &mut World) -> i32 {
    let home = world.root().join("home");
    let project = home.join("project");
    let mut alone = Command::new(rupd());
    rupd_isolate::isolate(
        &mut alone,
        &project,
        &home,
        std::env::vars_os().map(|(name, _)| name),
    );
    let env: Vec<_> = alone
        .get_envs()
        .filter_map(|(name, value)| Some((name.to_str()?, value?.to_str()?)))
        .collect();
    world
        .spawn(&rupd(), &[project.to_str().unwrap()], &env)
        .unwrap()
        .pid
}

fn answers(world: &mut World) -> Result<(), String> {
    let socket = world.root().join("home/.roundup/rupd.sock");
    let limit = world.clock().now() + START;
    let mut answer = Vec::new();
    let mut asked: Option<UnixStream> = None;
    while world.clock().now() < limit {
        if asked.is_none()
            && let Ok(mut stream) = UnixStream::connect(&socket)
        {
            stream.set_nonblocking(true).unwrap();
            stream.write_all(ASK).unwrap();
            world.watch(stream.as_raw_fd()).unwrap();
            asked = Some(stream);
        }
        let next = world.clock().now() + Duration::from_millis(50);
        match world.run_until(Some(next)) {
            Event::Ready(_) => {
                let mut bytes = [0; 4096];
                match asked.as_mut().unwrap().read(&mut bytes) {
                    Ok(0) | Err(_) => asked = None,
                    Ok(count) => answer.extend_from_slice(&bytes[..count]),
                }
                let text = String::from_utf8_lossy(&answer);
                if text.contains("\"id\":1") && text.ends_with('\n') {
                    return if text.contains("\"result\"") {
                        Ok(())
                    } else {
                        Err(text.into_owned())
                    };
                }
            }
            Event::Time => {}
            other => return Err(format!("{other:?}")),
        }
    }
    Err("no answer".into())
}

#[test]
fn sim12_an_idle_daemon_does_the_same_twice() {
    if !isolate::enter_test("sim12_an_idle_daemon_does_the_same_twice") {
        return;
    }
    let hour = || {
        let mut world = project(&Config {
            cpus: 1,
            ..Config::default()
        });
        start(&mut world);
        answers(&mut world).unwrap_or_else(|error| panic!("{error}\n{}", printed(&world)));
        let end = world.clock().now() + Duration::from_hours(1);
        assert_eq!(world.run_until(Some(end)), Event::Time);
        assert_ne!(world.wakes().values().sum::<u64>(), 0);
        (world.hash(), world.faults().count(), world.disk_reads())
    };
    let warm = || {
        let mut runs = (0..5).map(|_| hour());
        runs.find(|(_, _, disk_reads)| *disk_reads == 0)
            .expect("one run of five that does not wait for the disk")
    };
    assert_eq!(warm(), warm());
}

#[test]
fn sim12_probe() {
    if !isolate::enter_test("sim12_probe") {
        return;
    }
    let mut first: Option<(Vec<sim::Effect>, Vec<String>)> = None;
    let mut report = String::new();
    for round in 0..25 {
        let mut world = project(&Config {
            cpus: 1,
            ..Config::default()
        });
        start(&mut world);
        answers(&mut world).unwrap_or_else(|error| panic!("{error}\n{}", printed(&world)));
        let end = world.clock().now() + Duration::from_hours(1);
        assert_eq!(world.run_until(Some(end)), Event::Time);
        let effects = world.faults().effects().to_vec();
        let wakes: Vec<String> = world
            .wakes()
            .iter()
            .map(|(waker, count)| format!("{waker:?}={count}"))
            .collect();
        let reads = world.disk_reads();
        let hash = world.hash();
        match &first {
            None => first = Some((effects, wakes)),
            Some((base, base_wakes)) => {
                let key = |e: &sim::Effect| (e.vtime, e.class, e.path.clone());
                let at = (0..base.len().min(effects.len()))
                    .find(|i| key(&base[*i]) != key(&effects[*i]));
                if at.is_some() || base.len() != effects.len() || *base_wakes != wakes {
                    use std::fmt::Write as _;
                    let _ = writeln!(
                        report,
                        "round {round} hash {hash} reads {reads} len {} vs {} first differing {at:?}",
                        base.len(),
                        effects.len()
                    );
                    if let Some(at) = at {
                        for i in at.saturating_sub(6)..(at + 6).min(base.len().min(effects.len())) {
                            let _ = writeln!(report, "  {i} base {:?}\n  {i} this {:?}", base[i], effects[i]);
                        }
                    }
                    for (a, b) in base_wakes.iter().zip(&wakes) {
                        if a != b {
                            let _ = writeln!(report, "  wake base {a} this {b}");
                        }
                    }
                }
            }
        }
    }
    assert!(report.is_empty(), "runs differ:\n{report}");
}

#[test]
fn sim13_a_daemon_answers_after_a_fault_in_its_start() {
    if !isolate::enter_test("sim13_a_daemon_answers_after_a_fault_in_its_start") {
        return;
    }
    let full = Action::Fail {
        errno: libc::ENOSPC,
        count: None,
        window: None,
    };
    let effects = {
        let mut world = project(&Config::default());
        start(&mut world);
        answers(&mut world).unwrap();
        world.faults().count()
    };
    for (action, moment) in [
        (Action::Kill, when::BEFORE),
        (Action::Kill, when::DURING),
        (Action::PowerLoss, when::AFTER),
        (full, when::BEFORE),
    ] {
        for at in (1..effects).step_by(effects as usize / 6) {
            let mut world = project(&Config {
                power_loss: action == Action::PowerLoss,
                ..Config::default()
            });
            let classes: &[sim::Class] = if action == full {
                faults::NEEDS_SPACE
            } else {
                &[]
            };
            let fault = world.faults().arm(&Plan {
                classes,
                ..Plan::new(action, moment, at)
            });
            let pid = start(&mut world);
            let first = answers(&mut world);
            let hit = world.faults().hit(fault).is_some();
            let none_needs_space = action == full && at > 1;
            assert!(hit || none_needs_space, "{action:?} at {at}");
            if world.alive(pid) {
                world.signal(pid, libc::SIGKILL).unwrap();
                assert!(matches!(world.run_until(None), Event::Exit { .. }));
            }
            world.faults().clear();
            start(&mut world);
            if let Err(error) = answers(&mut world) {
                panic!(
                    "{action:?} at {at}: first {first:?}, then {error}\n{}",
                    printed(&world)
                );
            }
        }
    }
}
