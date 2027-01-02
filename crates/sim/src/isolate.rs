use sim_page::Page;
use std::ffi::{CStr, CString};
use std::fs::File;
use std::io::{self, Error};
use std::os::unix::ffi::OsStringExt;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, exit};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::mpsc;
use std::time::{Duration, Instant};

const STAGE: &str = "SIM_STAGE";
const CPU: &str = "SIM_CPU";
const RUNNER: &str = "SIM_RUNNER";
const PATIENCE: Duration = Duration::from_secs(120);
const START: Duration = Duration::from_secs(30);

pub(crate) const PLACE: &str = "/dev/shm";
const WORLD_PRIORITY: i32 = 1;
pub(crate) const PROGRAM_PRIORITY: i32 = 10;
const MACHINE_FILES: [&str; 7] = [
    "/usr/bin/git",
    "/lib64/ld-linux-x86-64.so.2",
    "/lib/x86_64-linux-gnu/libc.so.6",
    "/lib/x86_64-linux-gnu/libgcc_s.so.1",
    "/lib/x86_64-linux-gnu/libm.so.6",
    "/lib/x86_64-linux-gnu/libpcre2-8.so.0",
    "/lib/x86_64-linux-gnu/libz.so.1",
];

pub fn enter() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let Some(code) = inside(|command| command.args(args)) {
        exit(code);
    }
}

pub fn enter_test(name: &str) -> bool {
    let code =
        inside(|command| command.args([name, "--exact", "--nocapture", "--include-ignored"]));
    assert!(
        matches!(code, None | Some(0)),
        "{name} failed inside its world, see above"
    );
    code.is_none()
}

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

fn allowed_cpus() -> libc::cpu_set_t {
    let mut set = unsafe { std::mem::zeroed::<libc::cpu_set_t>() };
    unsafe { libc::sched_getaffinity(0, size_of_val(&set), &raw mut set) };
    set
}

fn take_cpu() -> (usize, File) {
    let set = allowed_cpus();
    let mut locks: Vec<_> = (0..libc::CPU_SETSIZE as usize)
        .rev()
        .filter(|cpu| unsafe { libc::CPU_ISSET(*cpu, &set) })
        .map(|cpu| {
            let path = std::env::temp_dir().join(format!("sim-cpu-{cpu}.lock"));
            let file = File::create(&path)
                .unwrap_or_else(|error| fail("cannot create a lock for a CPU", &error));
            (cpu, file)
        })
        .collect();
    loop {
        if locks.is_empty() {
            let none = Error::other("no CPU of this machine runs a real-time thread");
            fail("cannot take a CPU", &none);
        }
        let free = first_free(&locks);
        let (cpu, file) = locks.swap_remove(free);
        if serves(cpu) {
            return (cpu, file);
        }
        eprintln!("sim: CPU {cpu} left a real-time thread waiting for 1 s, so it is not used");
    }
}

fn first_free(locks: &[(usize, File)]) -> usize {
    loop {
        if let Some(free) = locks.iter().position(|(_, file)| file.try_lock().is_ok()) {
            return free;
        }
        std::thread::park_timeout(Duration::from_millis(50));
    }
}

fn schedule(thread: libc::pid_t, policy: i32, priority: i32) -> io::Result<()> {
    let mut wanted = unsafe { std::mem::zeroed::<libc::sched_param>() };
    wanted.sched_priority = priority;
    check(unsafe { libc::sched_setscheduler(thread, policy, &raw const wanted) })
}

fn pin(cpu: usize) -> io::Result<()> {
    let mut set = unsafe { std::mem::zeroed::<libc::cpu_set_t>() };
    unsafe { libc::CPU_SET(cpu, &mut set) };
    allow(0, &set)
}

fn allow(thread: libc::pid_t, cpus: &libc::cpu_set_t) -> io::Result<()> {
    check(unsafe { libc::sched_setaffinity(thread, size_of_val(cpus), cpus) })
}

fn serves(cpu: usize) -> bool {
    let (tell, told) = mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let _ = tell.send(unsafe { libc::gettid() });
            let _ = pin(cpu).and_then(|()| schedule(0, libc::SCHED_FIFO, 1));
            std::thread::park_timeout(Duration::from_millis(1));
            let _ = tell.send(0);
        });
        let thread = told.recv().expect("the probe names itself");
        let served = told.recv_timeout(Duration::from_secs(1)).is_ok();
        if !served {
            let _ = allow(thread, &allowed_cpus());
        }
        served
    })
}

fn set_machine() {
    for (path, value) in [
        ("/proc/sys/kernel/sched_rt_runtime_us", "-1"),
        ("/proc/sys/vm/compaction_proactiveness", "0"),
        ("/proc/sys/vm/compact_unevictable_allowed", "0"),
    ] {
        set(path, value).unwrap_or_else(|error| fail(&format!("cannot set {path}"), &error));
    }
}

const INHERITED: [libc::c_int; 4] = [libc::SIGHUP, libc::SIGINT, libc::SIGQUIT, libc::SIGTERM];

fn outside(mut command: Command) -> i32 {
    set_machine();
    let (cpu, _lock) = take_cpu();
    command.env(STAGE, "1").env(CPU, cpu.to_string());
    let runner = std::process::id();
    command.env(RUNNER, runner.to_string());
    unsafe {
        command.pre_exec(|| {
            for signal in INHERITED {
                libc::signal(signal, libc::SIG_DFL);
            }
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

fn set(path: &str, value: &str) -> io::Result<()> {
    if std::fs::read_to_string(path)?.trim() == value {
        return Ok(());
    }
    std::fs::write(path, value)
}

fn mount(from: &CStr, at: &CStr, flags: libc::c_ulong, options: &CStr) -> io::Result<()> {
    check(unsafe {
        libc::mount(
            from.as_ptr(),
            at.as_ptr(),
            from.as_ptr(),
            flags,
            options.as_ptr().cast(),
        )
    })
}

pub(crate) fn begin() -> io::Result<()> {
    schedule(0, libc::SCHED_OTHER, 0)?;
    fresh_place()?;
    real_time(WORLD_PRIORITY)
}

fn fresh_place() -> io::Result<()> {
    unsafe { libc::umount2(c"/dev/shm".as_ptr(), libc::MNT_DETACH) };
    let flags = libc::MS_NOSUID | libc::MS_NODEV;
    mount(c"tmpfs", c"/dev/shm", flags, c"noswap")
}

fn own_files() -> io::Result<()> {
    for (index, file) in MACHINE_FILES.iter().enumerate() {
        let Ok(file) = std::fs::canonicalize(file) else {
            continue;
        };
        let copy = format!("/dev/shm/{index}");
        std::fs::copy(&file, &copy)?;
        let (copy, file) = (
            CString::new(copy)?,
            CString::new(file.into_os_string().into_vec())?,
        );
        mount(&copy, &file, libc::MS_BIND, c"")?;
    }
    Ok(())
}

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
        .and_then(|()| own_files())
        .and_then(|()| mount(c"tmpfs", c"/sys", libc::MS_RDONLY, c""))
        .unwrap_or_else(|error| fail("cannot mount the world's place", &error));
    check(unsafe { libc::unshare(libc::CLONE_NEWPID) })
        .unwrap_or_else(|error| fail("cannot make a process namespace", &error));
    command.env(STAGE, "2");
    let mut child = command
        .spawn()
        .unwrap_or_else(|error| fail("cannot start the world", &error));
    unsafe {
        for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            libc::signal(signal, libc::SIG_IGN);
        }
    }
    let runner = std::env::var(RUNNER).ok().and_then(|pid| pid.parse().ok());
    let mut ends =
        [child.id() as i32, runner.expect("SIM_RUNNER is a number")].map(|pid| libc::pollfd {
            fd: unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) } as i32,
            events: libc::POLLIN,
            revents: 0,
        });
    let mut last = (0, Instant::now());
    loop {
        unsafe { libc::poll(ends.as_mut_ptr(), 2, 1000) };
        match child.try_wait() {
            Ok(Some(status)) => {
                return status.code().unwrap_or_else(|| {
                    eprintln!("sim: the world ended by itself: {status}");
                    99
                });
            }
            Ok(None) => {}
            Err(error) => fail("cannot wait for the world", &error),
        }
        if ends[1].fd < 0 || ends[1].revents != 0 {
            take_down(&mut child);
            return 99;
        }
        if last.1.elapsed() < Duration::from_secs(1) {
            continue;
        }
        let beat = pulse();
        if beat != last.0 {
            last = (beat, Instant::now());
            continue;
        }
        let (patience, what) = if beat == 0 {
            (START, "did not start")
        } else {
            (PATIENCE, "stood still")
        };
        if last.1.elapsed() > patience {
            eprintln!(
                "sim: the world {what} for {patience:?}; threads that can run:\n{}",
                crate::proc::runnable()
            );
            take_down(&mut child);
            return 98;
        }
    }
}

fn take_down(child: &mut Child) {
    let own = own_cpu();
    for pid in crate::proc::numbers("/proc") {
        for thread in crate::proc::numbers(&format!("/proc/{pid}/task")) {
            unsafe {
                let mut param = libc::sched_param { sched_priority: 0 };
                libc::sched_getparam(thread, &raw mut param);
                let mut set = std::mem::zeroed::<libc::cpu_set_t>();
                libc::sched_getaffinity(thread, size_of_val(&set), &raw mut set);
                if [WORLD_PRIORITY, PROGRAM_PRIORITY].contains(&param.sched_priority)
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

fn own_cpu() -> libc::cpu_set_t {
    let cpu = std::env::var(CPU).ok().and_then(|cpu| cpu.parse().ok());
    let mut set = unsafe { std::mem::zeroed::<libc::cpu_set_t>() };
    unsafe { libc::CPU_SET(cpu.expect("SIM_CPU is a number"), &mut set) };
    set
}

fn pulse() -> u64 {
    let path = c"/dev/shm/w/page";
    unsafe {
        let Ok(page) = Page::map(path) else { return 0 };
        let beat = page.pulse.load(SeqCst);
        libc::munmap(
            std::ptr::from_ref(page).cast_mut().cast(),
            size_of::<Page>(),
        );
        beat
    }
}

pub(crate) fn behind_all<Out>(wait: impl FnOnce() -> Out) -> io::Result<Out> {
    schedule(0, libc::SCHED_OTHER, 0)?;
    let out = wait();
    real_time(WORLD_PRIORITY)?;
    Ok(out)
}

pub(crate) fn real_time(level: i32) -> io::Result<()> {
    schedule(0, libc::SCHED_FIFO, level)
}

fn settle_in() -> io::Result<()> {
    assert_eq!(std::process::id(), 1, "the world runs as process 1");
    mount(c"proc", c"/proc", 0, c"")?;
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
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn sim29_a_world_takes_the_first_cpu_that_comes_free() {
        for first in [2, 0] {
            let folder = tempfile::tempdir().unwrap();
            let open = |cpu: usize| File::create(folder.path().join(cpu.to_string())).unwrap();
            let taken: Vec<_> = (0..4).map(open).collect();
            for file in &taken {
                file.lock().unwrap();
            }
            let locks: Vec<_> = (0..4).map(|cpu| (cpu, open(cpu))).collect();
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    std::thread::park_timeout(Duration::from_millis(100));
                    taken[first].unlock().unwrap();
                });
                assert_eq!(first_free(&locks), first);
            });
        }
    }

    #[test]
    fn sim30_a_held_cpu_fails_the_probe_and_returns() {
        set_machine();
        let (cpu, _lock) = take_cpu();
        let over = AtomicBool::new(false);
        let (tell, told) = mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                pin(cpu).unwrap();
                schedule(0, libc::SCHED_FIFO, 50).unwrap();
                tell.send(()).unwrap();
                while !over.load(Ordering::Relaxed) {
                    std::hint::spin_loop();
                }
            });
            told.recv().unwrap();
            let served = serves(cpu);
            over.store(true, Ordering::Relaxed);
            assert!(!served);
        });
        assert!(serves(cpu));
    }
}
