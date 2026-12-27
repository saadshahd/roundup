//! The real Daemon alone in a world, on an empty project.
//!
//! `daemon idle <days> [runs]`: that many days, twice or more; what they cost, what woke the Daemon, whether they are the
//! same.
//! `daemon sweep <kill|half|power|full> [seed]`: that fault at every effect of a start; the next start must serve.
//!
//! `cargo build -p rupd -p sim-shim` first; `SIM_RUPD` names another Daemon.

#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use sim::{Action, Config, Event, Plan, World, faults, isolate, when};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

const DAY: Duration = Duration::from_hours(24);
/// The longest that a start may take in virtual time.
const START: Duration = Duration::from_mins(2);

fn rupd() -> String {
    std::env::var("SIM_RUPD").unwrap_or_else(|_| {
        let program = std::env::current_exe().unwrap();
        let built = program.ancestors().map(|above| above.join("rupd"));
        let found = built.skip(1).find(|path| path.is_file());
        found
            .expect("rupd above this program")
            .to_str()
            .unwrap()
            .into()
    })
}

/// Runs `git` and other tools to their end.
fn tool(world: &mut World, program: &str, args: &[&str]) {
    let process = world.spawn(program, args, &[]).unwrap();
    let event = world.run_until(None);
    let done = Event::Exit {
        pid: process.pid,
        status: 0,
    };
    assert_eq!(event, done, "{program} {args:?}: {}", printed(world));
}

fn printed(world: &World) -> String {
    let logs = std::fs::read_dir(world.logs()).unwrap();
    let mut logs: Vec<_> = logs.map(|log| log.unwrap().path()).collect();
    logs.sort();
    let texts = logs
        .iter()
        .map(|log| String::from_utf8_lossy(&std::fs::read(log).unwrap()).into_owned());
    texts.collect::<Vec<_>>().join("--\n")
}

fn world(config: &Config) -> World {
    let mut world = World::new(config);
    world.faults().target("rupd");
    let project = world.root().join("home/project");
    tool(
        &mut world,
        "git",
        &["init", "-q", project.to_str().unwrap()],
    );
    world.sync().unwrap();
    world
}

fn start(world: &mut World) -> i32 {
    let project = world.root().join("home/project");
    let args = [project.to_str().unwrap()];
    world.spawn(&rupd(), &args, &[]).unwrap().pid
}

/// Asks the Daemon for its agents, over and over until it answers.
fn serves(world: &mut World) -> Result<Duration, String> {
    let socket = world.root().join("home/.roundup/rupd.sock");
    let begun = world.clock().now();
    let limit = begun + START;
    let mut answer = Vec::new();
    let mut asked: Option<UnixStream> = None;
    while world.clock().now() < limit {
        if asked.is_none()
            && let Ok(mut stream) = UnixStream::connect(&socket)
        {
            stream.set_nonblocking(true).unwrap();
            let ask =
                b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"daemon.methods\",\"params\":{}}\n";
            stream.write_all(ask).unwrap();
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
                        Ok(world.clock().now() - begun)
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

fn idle(days: f64, runs: usize) {
    let mut hashes = Vec::new();
    for _ in 0..runs {
        let mut world = world(&Config::default());
        start(&mut world);
        let took =
            serves(&mut world).unwrap_or_else(|error| panic!("{error}\n{}", printed(&world)));
        let effects = world.faults().count();
        println!("serves after {took:?} with {effects} effects");
        world.faults().keep(false);
        let real = Instant::now();
        let event = world.run_until(Some(DAY.mul_f64(days)));
        let real = real.elapsed().as_secs_f64();
        assert_eq!(event, Event::Time, "{}", printed(&world));
        println!(
            "{days} days: {real:.2} s real, {:.2} s a day; {} effects; read {} bytes from disk; hash {:016x}",
            real / days,
            world.faults().count(),
            world.disk_reads(),
            world.hash()
        );
        let mut wakes: Vec<_> = world.wakes().iter().collect();
        wakes.sort_by_key(|(_, count)| std::cmp::Reverse(**count));
        for (waker, count) in wakes.iter().take(12) {
            println!("  {count:8} {} {}", waker.thread, waker.wait.text());
        }
        hashes.push(world.hash());
    }
    println!("same: {}", hashes.windows(2).all(|two| two[0] == two[1]));
}

fn sweep(fault: &str, seed: u64) {
    let config = Config {
        seed,
        power_loss: fault == "power",
        ..Config::default()
    };
    let (begun, mut bad, mut at) = (Instant::now(), 0, 1);
    loop {
        let mut world = world(&config);
        let id = world.faults().arm(&match fault {
            "kill" => Plan::new(Action::Kill, when::BEFORE, at),
            "half" => Plan::new(Action::Kill, when::DURING, at),
            "power" => Plan::new(Action::PowerLoss, when::AFTER, at),
            "full" => Plan {
                classes: faults::NEEDS_SPACE,
                ..Plan::new(
                    Action::Fail {
                        errno: libc::ENOSPC,
                        count: None,
                        window: None,
                    },
                    when::BEFORE,
                    at,
                )
            },
            other => panic!("no fault {other}"),
        });
        let pid = start(&mut world);
        let first = serves(&mut world);
        if world.faults().hit(id).is_none() {
            break;
        }
        let mut faults = world.faults();
        let effects = faults.effects();
        let place = effects
            .iter()
            .find(|effect| effect.n >= at)
            .map_or_else(String::new, |effect| format!("{effect:?}"));
        if world.alive(pid) {
            world.signal(pid, libc::SIGKILL).unwrap();
            assert!(matches!(world.run_until(None), Event::Exit { .. }));
        }
        world.faults().clear();
        start(&mut world);
        if let Err(error) = serves(&mut world) {
            bad += 1;
            println!(
                "BAD at {at} {place}\n first {first:?}, then {error}\n{}",
                printed(&world)
            );
        }
        at += 1;
    }
    println!(
        "{fault}: {} places, {bad} bad, {:?}",
        at - 1,
        begun.elapsed()
    );
}

fn main() {
    isolate::enter();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["idle", days] => idle(days.parse().unwrap(), 2),
        ["idle", days, runs] => idle(days.parse().unwrap(), runs.parse().unwrap()),
        ["sweep", fault] => sweep(fault, 1),
        ["sweep", fault, seed] => sweep(fault, seed.parse().unwrap()),
        _ => panic!("daemon idle <days> [runs] | daemon sweep <kill|half|power|full> [seed]"),
    }
}
