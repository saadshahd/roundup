#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use sim::{Action, Class, Config, Event, Plan, World, faults, isolate, when};
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::{FileExt, MetadataExt};
use std::os::unix::net::UnixListener;
use std::os::unix::process::ExitStatusExt;
use std::process::{ExitStatus, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime};

const HOUR: Duration = Duration::from_hours(1);
const PAGE: usize = 4096;
const PAGES: usize = 4096;

unsafe extern "C" {
    fn pthread_cond_timedwait(
        cond: *mut libc::pthread_cond_t,
        mutex: *mut libc::pthread_mutex_t,
        time: *const libc::timespec,
    ) -> i32;
}

fn thread(work: impl FnOnce() + Send + 'static) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new().spawn(work).unwrap()
}

fn wall_clock() -> SystemTime {
    SystemTime::now()
}

fn timed(wait: impl FnOnce()) {
    let (mono, wall) = (Instant::now(), wall_clock());
    wait();
    let wall = wall.elapsed().map_or(-1, |time| time.as_millis() as i128);
    println!("> {} {wall}", mono.elapsed().as_millis());
}

fn wall_after(time: Duration) -> libc::timespec {
    let at = wall_clock().duration_since(SystemTime::UNIX_EPOCH).unwrap() + time;
    libc::timespec {
        tv_sec: at.as_secs() as i64,
        tv_nsec: i64::from(at.subsec_nanos()),
    }
}

fn wait(time: Duration) {
    std::thread::sleep(time);
}

#[test]
#[ignore = "the program that the other tests run"]
fn probe() {
    let Ok(what) = std::env::var("PROBE") else {
        return;
    };
    match what.as_str() {
        "nanosleep" => timed(|| wait(HOUR)),
        "futex" => timed(|| assert!(mpsc::channel::<()>().1.recv_timeout(HOUR).is_err())),
        "direct" => thread(|| {
            timed(|| {
                let hour = libc::timespec {
                    tv_sec: 3600,
                    tv_nsec: 0,
                };
                assert_eq!(unsafe { sim_page::sys!(SYS_nanosleep, &raw const hour) }, 0);
            });
        })
        .join()
        .unwrap(),
        "poll" => timed(|| unsafe {
            let mut ends = [0; 2];
            libc::pipe(ends.as_mut_ptr());
            let mut fd = libc::pollfd {
                fd: ends[0],
                events: libc::POLLIN,
                revents: 7,
            };
            assert_eq!(libc::poll(&raw mut fd, 1, 3_600_000), 0);
            assert_eq!(fd.revents, 0);
        }),
        "epoll" => timed(|| unsafe {
            let mut event = std::mem::zeroed();
            assert_eq!(
                libc::epoll_wait(libc::epoll_create1(0), &raw mut event, 1, 3_600_000),
                0
            );
        }),
        "select" => timed(|| unsafe {
            let mut time = libc::timeval {
                tv_sec: 3600,
                tv_usec: 0,
            };
            let none = std::ptr::null_mut();
            assert_eq!(libc::select(0, none, none, none, &raw mut time), 0);
        }),
        "cond" => timed(|| unsafe {
            let (mut cond, mut mutex) = (
                libc::PTHREAD_COND_INITIALIZER,
                libc::PTHREAD_MUTEX_INITIALIZER,
            );
            libc::pthread_mutex_lock(&raw mut mutex);
            let result = pthread_cond_timedwait(
                &raw mut cond,
                &raw mut mutex,
                &raw const *Box::leak(Box::new(wall_after(HOUR))),
            );
            assert_eq!(result, libc::ETIMEDOUT);
        }),
        "socket" => timed(|| {
            let (near, _far) = std::os::unix::net::UnixStream::pair().unwrap();
            near.set_read_timeout(Some(HOUR)).unwrap();
            assert_eq!(near.read_timeout().unwrap(), Some(HOUR));
            let error = near.try_clone().unwrap().read(&mut [0]).unwrap_err();
            assert_eq!(error.kind(), std::io::ErrorKind::WouldBlock);
        }),
        "child" => timed(|| {
            assert!(
                std::process::Command::new("sh")
                    .args(["-c", "sleep 3600"])
                    .status()
                    .unwrap()
                    .success()
            )
        }),
        "threads" => {
            let waits: Vec<_> = (0..20u64)
                .map(|index| {
                    thread(move || {
                        wait(Duration::from_secs(1 + index * 7 % 20));
                        println!("> {index}");
                    })
                })
                .collect();
            for thread in waits {
                thread.join().unwrap();
            }
        }
        "random" => println!(
            "> {:?} {:?}",
            std::collections::hash_map::RandomState::new(),
            fs::read("/dev/urandom").map(|b| b.len())
        ),
        "writes" => {
            for index in 0..5 {
                let result = fs::write(format!("file{index}"), "whole");
                println!(
                    "> {}",
                    result.map_or_else(|error| error.raw_os_error().unwrap_or(-1), |()| 0)
                );
                wait(Duration::from_secs(60));
            }
        }
        "replace" => {
            let write = |path: &str, text: &str| {
                let mut file = fs::File::create(path).unwrap();
                file.write_all(text.as_bytes()).unwrap();
                file
            };
            write("state", "old").sync_all().unwrap();
            let next = write("state.next", &"new".repeat(4000));
            if std::env::var_os("SYNC").is_some() {
                next.sync_all().unwrap();
            }
            fs::rename("state.next", "state").unwrap();
            if std::env::var_os("AGE").is_some() {
                wait(Duration::from_secs(40));
            }
            fs::remove_file("absent").unwrap_err();
        }
        "stamp" => {
            wait(HOUR);
            let changes = [
                || fs::write("file", "x"),
                || fs::rename("file", "other"),
                || fs::hard_link("other", "file"),
                || fs::create_dir("folder"),
                || fs::remove_file("file"),
            ];
            for change in changes {
                change().unwrap();
                let changed = fs::metadata(".").unwrap().modified().unwrap();
                let age = wall_clock().duration_since(changed).unwrap();
                println!("> {}", age.as_secs());
                wait(HOUR);
            }
            let written = fs::metadata("other").unwrap().modified().unwrap();
            let age = wall_clock().duration_since(written).unwrap();
            println!("> {}", age.as_secs());
        }
        "crash" => std::process::abort(),
        "memory" => unsafe {
            let at = libc::mmap(
                std::ptr::null_mut(),
                PAGES * PAGE,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            );
            assert_ne!(at, libc::MAP_FAILED);
            libc::madvise(at, PAGES * PAGE, libc::MADV_NOHUGEPAGE);
            at.write_bytes(1, PAGES * PAGE);
            for page in (1..PAGES).step_by(2) {
                assert_eq!(libc::munmap(at.add(page * PAGE), PAGE), 0);
            }
            println!("> {}", at as usize);
            wait(HOUR);
        },
        "talk" => {
            let mut stream =
                std::os::unix::net::UnixStream::connect(std::env::var("TO").unwrap()).unwrap();
            stream.write_all(b"hello").unwrap();
            let mut answer = [0; 5];
            timed(|| stream.read_exact(&mut answer).unwrap());
        }
        "upgrade" => {
            let open = || {
                let db = rusqlite::Connection::open("upgrade.db").unwrap();
                db.busy_timeout(Duration::from_secs(5)).unwrap();
                db
            };
            let db = open();
            db.execute_batch(
                "PRAGMA journal_mode = WAL; CREATE TABLE t (n); INSERT INTO t VALUES (0);",
            )
            .unwrap();
            let other = open();
            let (go, gone) = mpsc::sync_channel(1);
            let busy = thread(move || {
                for () in gone {
                    other.execute("UPDATE t SET n = n + 1", []).unwrap();
                }
            });
            let refused = (0..500).filter(|_| {
                go.send(()).unwrap();
                let tx = db.unchecked_transaction().unwrap();
                tx.query_row("SELECT n FROM t", [], |_| Ok(())).unwrap();
                tx.execute("UPDATE t SET n = n + 1", []).is_err()
            });
            println!("> {}", refused.count());
            drop(go);
            busy.join().unwrap();
        }
        "terminal" => {
            let line = nix::pty::openpty(None, None).unwrap();
            thread(|| {
                loop {
                    wait(Duration::from_millis(1));
                }
            });
            let mut slave = fs::File::from(line.slave);
            let (heard, hear) = mpsc::channel();
            thread(move || {
                let mut line = [0; 8];
                while slave.read(&mut line).is_ok() {
                    heard.send(Instant::now()).unwrap();
                }
            });
            let mut master = fs::File::from(line.master);
            let late = (0..2_000).filter(|_| {
                let typed = Instant::now();
                master.write_all(b"go\n").unwrap();
                hear.recv().unwrap() - typed >= Duration::from_millis(1)
            });
            println!("> {}", late.count());
        }
        other => panic!("no probe {other}"),
    }
}

fn start(world: &mut World, what: &str, env: &[(&str, &str)]) -> i32 {
    let me = std::env::current_exe().unwrap();
    let mut command = world.command(me.to_str().unwrap());
    let log = fs::File::create(world.logs().join("probe")).unwrap();
    command
        .args(["probe", "--exact", "--ignored", "--nocapture"])
        .env("PROBE", what)
        .envs(env.iter().copied());
    command
        .stdin(Stdio::null())
        .stdout(log.try_clone().unwrap())
        .stderr(log);
    world.start(&mut command).unwrap().pid
}

fn printed(world: &World) -> Vec<String> {
    let text = fs::read_to_string(world.logs().join("probe")).unwrap();
    text.lines()
        .filter_map(|line| line.split_once("> "))
        .map(|(_, line)| line.to_owned())
        .collect()
}

fn ends(world: &mut World) -> ExitStatus {
    match world.run_until(None) {
        Event::Exit { status, .. } => ExitStatus::from_raw(status),
        other => panic!("{other:?}: {:?}", printed(world)),
    }
}

#[test]
fn sim1_every_timed_wait_ends_at_its_virtual_time() {
    if !isolate::enter_test("sim1_every_timed_wait_ends_at_its_virtual_time") {
        return;
    }
    let real = Instant::now();
    for what in [
        "nanosleep",
        "direct",
        "futex",
        "poll",
        "epoll",
        "select",
        "cond",
        "socket",
        "child",
    ] {
        let mut world = World::new(&Config::default());
        start(&mut world, what, &[]);
        assert!(ends(&mut world).success(), "{what}: {:?}", printed(&world));
        assert_eq!(printed(&world)[0], "3600000 3600000", "{what}");
        let now = world.clock().now();
        assert!(
            now >= HOUR && now < HOUR + Duration::from_millis(50),
            "{what} ended at {now:?}"
        );
    }
    assert!(
        real.elapsed() < Duration::from_secs(20),
        "{:?}",
        real.elapsed()
    );
}

#[test]
fn sim5_threads_wake_in_the_order_of_their_deadlines() {
    if !isolate::enter_test("sim5_threads_wake_in_the_order_of_their_deadlines") {
        return;
    }
    let mut world = World::new(&Config::default());
    start(&mut world, "threads", &[]);
    assert!(ends(&mut world).success());
    let mut expected: Vec<u64> = (0..20).collect();
    expected.sort_by_key(|index| index * 7 % 20);
    assert_eq!(
        printed(&world),
        expected.iter().map(u64::to_string).collect::<Vec<_>>()
    );
}

#[test]
fn sim6_a_sleeping_machine_moves_only_the_wall_clock() {
    if !isolate::enter_test("sim6_a_sleeping_machine_moves_only_the_wall_clock") {
        return;
    }
    for (what, expected) in [("futex", "3600000 32400000"), ("cond", "1800000 30600000")] {
        let mut world = World::new(&Config::default());
        start(&mut world, what, &[]);
        let later = world.clock().now() + HOUR / 2;
        assert_eq!(world.run_until(Some(later)), Event::Time);
        world.clock().suspend(8 * HOUR);
        assert!(ends(&mut world).success());
        assert_eq!(printed(&world)[0], expected, "{what}");
    }
}

#[test]
fn sim4_the_same_seed_gives_the_same_bytes_and_the_same_run() {
    if !isolate::enter_test("sim4_the_same_seed_gives_the_same_bytes_and_the_same_run") {
        return;
    }
    let run = |seed| {
        let mut world = World::new(&Config {
            seed,
            shuffle: 20_000,
            ..Config::default()
        });
        world.faults().target("shim");
        start(&mut world, "random", &[]);
        assert!(ends(&mut world).success());
        let random = printed(&world);
        start(&mut world, "threads", &[]);
        assert!(ends(&mut world).success());
        (random, world.hash())
    };
    assert_eq!(run(1), run(1));
    assert_ne!(run(1), run(2));
}

fn entries<const N: usize>(path: &str, first: u64) -> [u64; N] {
    let mut bytes = vec![0; N * 8];
    fs::File::open(path)
        .unwrap()
        .read_exact_at(&mut bytes, first * 8)
        .unwrap();
    let (entries, _) = bytes.as_chunks::<8>();
    std::array::from_fn(|index| u64::from_ne_bytes(entries[index]))
}

#[test]
fn sim12_the_kernel_leaves_the_memory_of_a_program_in_place() {
    if !isolate::enter_test("sim12_the_kernel_leaves_the_memory_of_a_program_in_place") {
        return;
    }
    const MLOCKED: u64 = 1 << 33;
    let mut world = World::new(&Config::default());
    let pid = start(&mut world, "memory", &[]);
    assert_eq!(world.run_until(Some(HOUR / 2)), Event::Time);
    let at: usize = printed(&world)[0].parse().unwrap();
    let frames = || {
        let mapped = entries::<PAGES>(&format!("/proc/{pid}/pagemap"), (at / PAGE) as u64);
        let kept = mapped.iter().step_by(2);
        kept.map(|entry| entry & ((1 << 55) - 1))
            .collect::<Vec<_>>()
    };
    let before = frames();
    let free_to_move = before
        .iter()
        .filter(|frame| entries::<1>("/proc/kpageflags", **frame)[0] & MLOCKED == 0)
        .count();
    assert_eq!(free_to_move, 0, "pages that the kernel may move");
    fs::write("/proc/sys/vm/compact_memory", "1").unwrap();
    let after = frames();
    let moved = before.iter().zip(&after).filter(|(a, b)| a != b).count();
    assert_eq!(moved, 0, "pages that the kernel moved");
}

#[test]
fn sim12_a_world_shares_no_common_program_file_with_the_machine() {
    if !isolate::enter_test("sim12_a_world_shares_no_common_program_file_with_the_machine") {
        return;
    }
    let machine = fs::metadata("/usr").unwrap().dev();
    for file in ["/usr/bin/git", "/lib/x86_64-linux-gnu/libc.so.6"] {
        assert_ne!(fs::metadata(file).unwrap().dev(), machine, "{file}");
    }
}

#[test]
fn sim12_a_crash_waits_for_no_core_dump() {
    if !isolate::enter_test("sim12_a_crash_waits_for_no_core_dump") {
        return;
    }
    let mut world = World::new(&Config::default());
    start(&mut world, "crash", &[]);
    let status = ends(&mut world);
    assert_eq!(status.signal(), Some(libc::SIGABRT));
    assert!(!status.core_dumped());
}

#[test]
fn sim2_a_kill_stands_at_every_effect() {
    if !isolate::enter_test("sim2_a_kill_stands_at_every_effect") {
        return;
    }
    let run = |plan: Option<Plan>| {
        let mut world = World::new(&Config::default());
        world.faults().target(
            std::env::current_exe()
                .unwrap()
                .file_name()
                .unwrap()
                .to_str()
                .unwrap(),
        );
        if let Some(plan) = &plan {
            world.faults().arm(plan);
        }
        start(&mut world, "writes", &[]);
        let status = ends(&mut world);
        let files: Vec<_> = (0..5)
            .map(|index| fs::read_to_string(world.root().join(format!("home/file{index}"))).ok())
            .collect();
        (status, files, world.faults().effects().to_vec())
    };
    let (status, _, effects) = run(None);
    assert!(status.success());
    let of = |class| {
        effects
            .iter()
            .filter(move |effect| effect.class == class && effect.path.contains("/home/file"))
    };
    assert_eq!(
        (of(Class::Create).count(), of(Class::Write).count()),
        (5, 5),
        "{effects:?}"
    );

    let third = of(Class::Write).nth(2).unwrap().n;
    for (moment, left) in [
        (when::BEFORE, ""),
        (when::DURING, "wh"),
        (when::AFTER, "whole"),
    ] {
        let (status, files, _) = run(Some(Plan::new(Action::Kill, moment, third)));
        assert_eq!(status.signal(), Some(libc::SIGKILL));
        assert_eq!(
            files[1..4],
            [Some("whole".to_owned()), Some(left.to_owned()), None]
        );
    }
    for effect in &effects {
        assert_eq!(
            run(Some(Plan::new(Action::Kill, when::BEFORE, effect.n)))
                .0
                .signal(),
            Some(libc::SIGKILL)
        );
    }
}

#[test]
fn sim3_a_full_disk_refuses_writes_for_its_window() {
    if !isolate::enter_test("sim3_a_full_disk_refuses_writes_for_its_window") {
        return;
    }
    let mut world = World::new(&Config::default());
    world.faults().target(
        std::env::current_exe()
            .unwrap()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap(),
    );
    let full = Action::Fail {
        errno: libc::ENOSPC,
        count: None,
        window: Some(Duration::from_secs(90)),
    };
    let fault = world.faults().arm(&Plan {
        path: "file1",
        classes: faults::NEEDS_SPACE,
        ..Plan::new(full, when::BEFORE, 1)
    });
    start(&mut world, "writes", &[]);
    assert!(ends(&mut world).success());
    assert_eq!(
        printed(&world),
        ["0", "28", "0", "0", "0"],
        "only files with the path fail"
    );
    assert!(world.faults().hit(fault).is_some());

    world.faults().clear();
    let after = world.faults().count();
    world.faults().arm(&Plan {
        path: "/home/file",
        classes: faults::NEEDS_SPACE,
        skip: 4,
        ..Plan::new(full, when::BEFORE, after + 1)
    });
    start(&mut world, "writes", &[]);
    assert!(ends(&mut world).success());
    assert_eq!(
        printed(&world).iter().filter(|line| *line == "28").count(),
        2
    );
}

#[test]
fn sim7_a_parked_effect_waits_for_the_world() {
    if !isolate::enter_test("sim7_a_parked_effect_waits_for_the_world") {
        return;
    }
    let mut world = World::new(&Config::default());
    world.faults().target(
        std::env::current_exe()
            .unwrap()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap(),
    );
    world.faults().arm(&Plan {
        path: "file2",
        ..Plan::new(Action::Park, when::BEFORE, 1)
    });
    start(&mut world, "writes", &[]);
    assert!(matches!(world.run_until(None), Event::Parked { .. }));
    assert_eq!(world.run_until(Some(9 * HOUR)), Event::Time);
    assert!(!world.root().join("home/file2").exists());
    world.resume();
    assert!(ends(&mut world).success());
    assert!(world.root().join("home/file4").exists());
}

#[test]
fn sim8_a_power_loss_keeps_what_was_synced() {
    if !isolate::enter_test("sim8_a_power_loss_keeps_what_was_synced") {
        return;
    }
    let left = |seed, how: &str| {
        let mut world = World::new(&Config {
            seed,
            power_loss: true,
            ..Config::default()
        });
        world.faults().target(
            std::env::current_exe()
                .unwrap()
                .file_name()
                .unwrap()
                .to_str()
                .unwrap(),
        );
        world.faults().arm(&Plan {
            classes: &[Class::Unlink],
            path: "absent",
            ..Plan::new(Action::PowerLoss, when::AFTER, 1)
        });
        start(&mut world, "replace", &[(how, "1")]);
        assert_eq!(world.run_until(None), Event::PowerLoss);
        assert!(world.programs().is_empty());
        fs::read_to_string(world.root().join("home/state")).unwrap()
    };
    let new = "new".repeat(4000);
    let with: Vec<String> = (0..30).map(|seed| left(seed, "SYNC")).collect();
    assert!(with.iter().all(|text| text == "old" || *text == new));
    assert!(with.iter().any(|text| text == "old") && with.contains(&new));
    let without: Vec<String> = (0..30).map(|seed| left(seed, "NOTHING")).collect();
    assert!(
        without.iter().any(|text| text != "old" && *text != new),
        "a rename can outlive the bytes"
    );
    assert!(
        (0..10).all(|seed| left(seed, "AGE") == new),
        "the system writes back on its own"
    );
}

#[test]
fn sim9_files_carry_virtual_time() {
    if !isolate::enter_test("sim9_files_carry_virtual_time") {
        return;
    }
    let mut world = World::new(&Config::default());
    start(&mut world, "stamp", &[]);
    assert!(ends(&mut world).success());
    assert_eq!(printed(&world), ["0", "0", "0", "0", "0", "18000"]);
}

#[test]
fn sim10_the_world_talks_over_a_socket_in_virtual_time() {
    if !isolate::enter_test("sim10_the_world_talks_over_a_socket_in_virtual_time") {
        return;
    }
    let mut world = World::new(&Config::default());
    let path = world.root().join("run/s");
    let listener = UnixListener::bind(&path).unwrap();
    use std::os::fd::AsRawFd;
    world.watch(listener.as_raw_fd()).unwrap();
    start(&mut world, "talk", &[("TO", path.to_str().unwrap())]);
    assert_eq!(
        world.run_until(None),
        Event::Ready(vec![listener.as_raw_fd()])
    );
    let (mut stream, _) = listener.accept().unwrap();
    let mut hello = [0; 5];
    stream.read_exact(&mut hello).unwrap();
    let later = world.clock().now() + HOUR;
    assert_eq!(world.run_until(Some(later)), Event::Time);
    stream.write_all(&hello).unwrap();
    assert!(ends(&mut world).success());
    assert!(
        printed(&world)[0].starts_with("3600000 "),
        "{:?}",
        printed(&world)
    );
}

#[test]
#[should_panic(expected = "without the shim")]
fn sim11_a_program_without_the_shim_ends_the_run() {
    if !isolate::enter_test("sim11_a_program_without_the_shim_ends_the_run") {
        panic!("without the shim");
    }
    let mut world = World::new(&Config::default());
    world
        .spawn("env", &["-u", "LD_PRELOAD", "sleep", "9"], &[])
        .unwrap();
    let clock = std::time::Instant::now();
    while clock.elapsed() < Duration::from_secs(5) {
        world.run_until(Some(world.clock().now() + HOUR));
    }
}

#[test]
fn sim25_a_signal_that_the_caller_ignores_still_ends_a_program_of_the_world() {
    if std::env::var_os("SIM_STAGE").is_none() {
        unsafe { libc::signal(libc::SIGHUP, libc::SIG_IGN) };
    }
    if !isolate::enter_test(
        "sim25_a_signal_that_the_caller_ignores_still_ends_a_program_of_the_world",
    ) {
        return;
    }
    let mine = unsafe { libc::signal(libc::SIGHUP, libc::SIG_DFL) };
    assert_eq!(mine, libc::SIG_DFL);
}

#[test]
fn sim31_another_thread_writes_between_the_read_and_the_write_of_a_transaction() {
    if !isolate::enter_test(
        "sim31_another_thread_writes_between_the_read_and_the_write_of_a_transaction",
    ) {
        return;
    }
    let refused = |shuffle| {
        let mut world = World::new(&Config {
            shuffle,
            ..Config::default()
        });
        start(&mut world, "upgrade", &[]);
        assert!(ends(&mut world).success(), "{:?}", printed(&world));
        printed(&world)[0].parse::<u32>().unwrap()
    };
    assert_eq!(refused(0), 0);
    assert!(refused(20_000) > 0);
}

#[test]
fn sim32_what_is_typed_in_a_terminal_arrives_before_the_clock_moves() {
    if !isolate::enter_test("sim32_what_is_typed_in_a_terminal_arrives_before_the_clock_moves") {
        return;
    }
    let mut world = World::new(&Config::default());
    start(&mut world, "terminal", &[]);
    assert!(ends(&mut world).success(), "{:?}", printed(&world));
    assert_eq!(printed(&world), ["0"]);
}
