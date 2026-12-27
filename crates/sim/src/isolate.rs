//! A place of its own for a world: process, mount, network and IPC namespaces, one CPU and real-time priority.
//!
//! The process runs itself again inside. There it is process 1, so when it ends, however it ends, the kernel kills
//! everything it started; its files are in a `tmpfs` that goes with the mount namespace.

use sim_page::Page;
use std::fs::File;
use std::io::{self, Error};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, exit};
use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, Instant};

const STAGE: &str = "SIM_STAGE";
const CPU: &str = "SIM_CPU";
const RUNNER: &str = "SIM_RUNNER";
/// How long the world may go without asking for the time to move on.
const PATIENCE: Duration = Duration::from_secs(120);

pub(crate) const PLACE: &str = "/dev/shm";
const WORLD_PRIORITY: i32 = 1;
pub(crate) const PROCESS_PRIORITY: i32 = 10;

/// Returns inside the world's place. Outside, this runs the program again inside, with the same arguments, and exits
/// with its code. Call it first.
pub fn enter() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let Some(code) = inside(|command| command.args(args)) {
        exit(code);
    }
}

/// [`enter`] for a `#[test]`, by the test's full name. Returns whether this is the inside, where the test runs; on the
/// outside it has passed there.
pub fn enter_test(name: &str) -> bool {
    let code =
        inside(|command| command.args([name, "--exact", "--nocapture", "--include-ignored"]));
    assert!(
        matches!(code, None | Some(0)),
        "{name} failed inside its world, see above"
    );
    code.is_none()
}

/// The exit code of the run inside, or `None` when this is that run.
fn inside(arguments: impl FnOnce(&mut Command) -> &mut Command) -> Option<i32> {
    let mut command = Command::new(std::env::current_exe().expect("the path of this program"));
    arguments(&mut command);
    match std::env::var(STAGE).as_deref() {
        Err(_) => Some(outside(command)),
        Ok("1") => exit(between(command)),
        Ok(_) => {
            settle_in().unwrap_or_else(|error| fail("cannot set up the world's place", &error));
            None
        }
    }
}

fn fail(what: &str, error: &Error) -> ! {
    eprintln!("sim: {what}: {error}");
    exit(98)
}

fn check(result: i32) -> io::Result<()> {
    if result == -1 {
        Err(Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Takes a CPU that no other world uses, and waits for one if it must.
fn take_cpu() -> (usize, File) {
    let mut set = unsafe { std::mem::zeroed::<libc::cpu_set_t>() };
    unsafe { libc::sched_getaffinity(0, size_of_val(&set), &raw mut set) };
    loop {
        for cpu in (0..libc::CPU_SETSIZE as usize)
            .rev()
            .filter(|cpu| unsafe { libc::CPU_ISSET(*cpu, &set) })
        {
            let path = std::env::temp_dir().join(format!("sim-cpu-{cpu}.lock"));
            let file = File::create(&path)
                .unwrap_or_else(|error| fail("cannot create a lock for a CPU", &error));
            if file.try_lock().is_ok() {
                return (cpu, file);
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn outside(mut command: Command) -> i32 {
    let (cpu, _lock) = take_cpu();
    command.env(STAGE, "1").env(CPU, cpu.to_string());
    let runner = std::process::id();
    command.env(RUNNER, runner.to_string());
    unsafe {
        command.pre_exec(|| {
            check(libc::unshare(
                libc::CLONE_NEWNS | libc::CLONE_NEWNET | libc::CLONE_NEWIPC,
            ))
        });
    }
    let status = command
        .status()
        .unwrap_or_else(|error| fail("cannot make namespaces (is this root?)", &error));
    status.code().unwrap_or(99)
}

fn mount(kind: &std::ffi::CStr, at: &std::ffi::CStr, flags: libc::c_ulong) -> io::Result<()> {
    check(unsafe {
        libc::mount(
            kind.as_ptr(),
            at.as_ptr(),
            kind.as_ptr(),
            flags,
            std::ptr::null(),
        )
    })
}

/// An empty place for the next world's files.
pub(crate) fn fresh_place() -> io::Result<()> {
    unsafe { libc::umount2(c"/dev/shm".as_ptr(), libc::MNT_DETACH) };
    mount(c"tmpfs", c"/dev/shm", libc::MS_NOSUID | libc::MS_NODEV)
}

/// In the new namespaces but not process 1: starts process 1 and watches that it moves on.
fn between(mut command: Command) -> i32 {
    let private = unsafe {
        libc::mount(
            std::ptr::null(),
            c"/".as_ptr(),
            std::ptr::null(),
            libc::MS_REC | libc::MS_PRIVATE,
            std::ptr::null(),
        )
    };
    check(private)
        .and_then(|()| fresh_place())
        // The real machine's numbers, behind a lock that programs on other CPUs hold now and then.
        .and_then(|()| mount(c"tmpfs", c"/sys", libc::MS_RDONLY))
        .unwrap_or_else(|error| fail("cannot mount the world's place", &error));
    // Only for the next process this thread starts, so a test harness may have started threads before.
    check(unsafe { libc::unshare(libc::CLONE_NEWPID) })
        .unwrap_or_else(|error| fail("cannot make a process namespace", &error));
    command.env(STAGE, "2");
    let mut child = command
        .spawn()
        .unwrap_or_else(|error| fail("cannot start the world", &error));
    // From here on this process has to live to take the world down, also when a signal ends the whole group.
    unsafe {
        for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            libc::signal(signal, libc::SIG_IGN);
        }
    }
    let runner = std::env::var(RUNNER).expect("SIM_RUNNER is set");
    let mut last = (0, Instant::now());
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.code().unwrap_or(99),
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(error) => fail("cannot wait for the world", &error),
        }
        if std::os::unix::process::parent_id().to_string() != runner {
            take_down(&mut child);
            return 99;
        }
        if last.1.elapsed() < Duration::from_secs(1) {
            continue;
        }
        let beat = heartbeat();
        if beat != last.0 {
            last = (beat, Instant::now());
        } else if beat != 0 && last.1.elapsed() > PATIENCE {
            eprintln!(
                "sim: the world stood still for {PATIENCE:?}; threads that can run:\n{}",
                crate::proc::runnable()
            );
            take_down(&mut child);
            return 98;
        }
    }
}

/// Kills the world and all in it. A thread that keeps the CPU at real-time priority would keep the world from dying, so
/// everything on that CPU gets a normal priority first.
fn take_down(child: &mut Child) {
    let own = own_cpu();
    for pid in crate::proc::numbers("/proc") {
        for thread in crate::proc::numbers(&format!("/proc/{pid}/task")) {
            unsafe {
                let mut param = libc::sched_param { sched_priority: 0 };
                libc::sched_getparam(thread, &raw mut param);
                let mut set = std::mem::zeroed::<libc::cpu_set_t>();
                libc::sched_getaffinity(thread, size_of_val(&set), &raw mut set);
                if [WORLD_PRIORITY, PROCESS_PRIORITY].contains(&param.sched_priority)
                    && libc::CPU_EQUAL(&set, &own)
                {
                    param.sched_priority = 0;
                    libc::sched_setscheduler(thread, libc::SCHED_OTHER, &raw const param);
                }
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// The CPU that this world took, as a set.
fn own_cpu() -> libc::cpu_set_t {
    let cpu = std::env::var(CPU).ok().and_then(|cpu| cpu.parse().ok());
    let mut set = unsafe { std::mem::zeroed::<libc::cpu_set_t>() };
    unsafe { libc::CPU_SET(cpu.expect("SIM_CPU is a number"), &mut set) };
    set
}

/// The count of the world that runs now; 0 without one.
fn heartbeat() -> u64 {
    let path = c"/dev/shm/w/page";
    unsafe {
        let Ok(page) = Page::map(path) else { return 0 };
        let beat = page.heartbeat.load(SeqCst);
        libc::munmap(
            std::ptr::from_ref(page).cast_mut().cast(),
            size_of::<Page>(),
        );
        beat
    }
}

pub(crate) fn real_time(priority: i32) -> io::Result<()> {
    let param = libc::sched_param {
        sched_priority: priority,
    };
    check(unsafe { libc::sched_setscheduler(0, libc::SCHED_FIFO, &raw const param) })
}

fn settle_in() -> io::Result<()> {
    assert_eq!(std::process::id(), 1, "the world runs as process 1");
    mount(c"proc", c"/proc", 0)?;
    unsafe {
        let socket = libc::socket(libc::AF_INET, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, 0);
        check(socket)?;
        let mut request = std::mem::zeroed::<libc::ifreq>();
        request.ifr_name[0] = b'l' as i8;
        request.ifr_name[1] = b'o' as i8;
        request.ifr_ifru.ifru_flags = (libc::IFF_UP | libc::IFF_RUNNING) as i16;
        check(libc::ioctl(socket, libc::SIOCSIFFLAGS, &raw const request))?;
        libc::close(socket);

        let set = own_cpu();
        check(libc::sched_setaffinity(
            0,
            size_of_val(&set),
            &raw const set,
        ))?;
    }
    real_time(WORLD_PRIORITY)
}
