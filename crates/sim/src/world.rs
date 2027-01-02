use crate::clock::{Clock, START};
use crate::faults::{Faults, Log, mix};
use crate::isolate::{PLACE, begin};
use crate::power;
use crate::proc::{self, Running};
use crate::quiet::{Quiet, Waker};
use crate::resident;
use sim_page::{Page, slot};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::fs::{self, File};
use std::io::{self, Error};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering::{Relaxed, SeqCst};
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct Config {
    pub seed: u64,
    pub start_wall_ms: u64,
    pub cpus: u32,
    pub shuffle: u32,
    pub read_cost: Duration,
    pub power_loss: bool,
    pub shim: Option<PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            seed: 1,
            start_wall_ms: 1_894_006_800_000,
            cpus: 4,
            shuffle: 0,
            read_cost: Duration::from_nanos(200),
            power_loss: false,
            shim: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Ready(Vec<RawFd>),
    Time,
    Exit { pid: i32, status: i32 },
    Parked { pid: i32, effect: u64 },
    PowerLoss,
    Stuck,
}

pub struct World {
    page: &'static Page,
    log: Log,
    quiet: Quiet,
    epoll: OwnedFd,
    started: Vec<i32>,
    exits: Vec<(i32, i32)>,
    parked: Option<usize>,
    seed: u64,
    shim: PathBuf,
    old_reads: u64,
}

const DIRECTORIES: [&str; 7] = [
    "home",
    "tmp",
    "bin",
    "run",
    "../graves",
    "../logs",
    "../machine",
];

const LOAD: &str = "0.50 0.50 0.50 1/200 1000\n";
const MEMORY: &str = "MemTotal: 16777216 kB\nMemFree: 8388608 kB\nMemAvailable: 12582912 kB\n\
    SwapTotal: 0 kB\nSwapFree: 0 kB\n";

fn cstring(path: &Path) -> CString {
    CString::new(path.as_os_str().as_encoded_bytes()).expect("a path without a zero byte")
}

fn find_shim() -> PathBuf {
    if let Some(path) = std::env::var_os("SIM_SHIM") {
        return path.into();
    }
    let program = std::env::current_exe().expect("the path of this program");
    program
        .ancestors()
        .skip(1)
        .take(6)
        .map(|directory| directory.join("libsim_shim.so"))
        .find(|path| path.exists())
        .expect("libsim_shim.so above this program: build it with `cargo build -p sim-shim`, or set SIM_SHIM")
}

impl World {
    pub fn new(config: &Config) -> Self {
        assert_eq!(std::process::id(), 1, "call sim::isolate::enter first");
        let shim = config.shim.clone().unwrap_or_else(find_shim);
        assert!(
            shim.is_absolute() && shim.exists(),
            "no shim at {}",
            shim.display()
        );
        Self::build(config, shim).unwrap_or_else(|error| panic!("cannot build a world: {error}"))
    }

    fn build(config: &Config, shim: PathBuf) -> io::Result<Self> {
        proc::kill_all();
        begin()?;
        fs::write("/proc/sys/kernel/ns_last_pid", "99")?;
        let root = Self::place().join("root");
        fs::create_dir_all(&root)?;
        for name in DIRECTORIES {
            fs::create_dir(root.join(name))?;
        }
        File::create(root.join("../journal"))?;
        fs::write(root.join("../machine/loadavg"), LOAD)?;
        fs::write(root.join("../machine/meminfo"), MEMORY)?;
        let mut state = config.seed;
        let noise = std::iter::repeat_with(|| {
            state = state
                .wrapping_mul(0x5851_f42d_4c95_7f2d)
                .wrapping_add(0x1405_7b7e_f767_814f);
            (state >> 56) as u8
        });
        let noise: Vec<u8> = noise.take((1 << 20) + (1 << 16)).collect();
        fs::write(root.join("../urandom"), noise)?;

        let file = Self::place().join("page");
        File::create(&file)?.set_len(size_of::<Page>() as u64)?;
        let page = unsafe { Page::map(&cstring(&file)) }.map_err(Error::other)?;
        page.mono.store(START, Relaxed);
        page.wall_offset.store(
            config.start_wall_ms as i64 * 1_000_000 - START as i64,
            Relaxed,
        );
        page.read_cost
            .store(config.read_cost.as_nanos() as u64, Relaxed);
        page.seed.store(config.seed, Relaxed);
        page.cpus.store(config.cpus, Relaxed);
        page.shuffle.store(config.shuffle, Relaxed);
        page.shuffle_state
            .store(config.seed.wrapping_mul(2) + 1, Relaxed);
        page.journal.store(u32::from(config.power_loss), Relaxed);
        std::os::unix::fs::symlink(&shim, root.join("../shim.so"))?;
        sim_page::put(&page.root, root.as_os_str().as_encoded_bytes());
        page.magic.store(sim_page::MAGIC, SeqCst);

        let epoll = unsafe { OwnedFd::from_raw_fd(libc::epoll_create1(libc::EPOLL_CLOEXEC)) };
        Ok(Self {
            page,
            log: Log::default(),
            quiet: Quiet::default(),
            epoll,
            started: Vec::new(),
            exits: Vec::new(),
            parked: None,
            seed: config.seed,
            shim,
            old_reads: resident::disk_reads(&[]),
        })
    }

    fn place() -> PathBuf {
        Path::new(PLACE).join("w")
    }

    pub fn root(&self) -> PathBuf {
        Self::place().join("root")
    }

    pub fn logs(&self) -> PathBuf {
        Self::place().join("logs")
    }

    pub fn machine(&self) -> PathBuf {
        Self::place().join("machine")
    }

    pub const fn clock(&self) -> Clock<'_> {
        Clock { page: self.page }
    }

    pub const fn faults(&mut self) -> Faults<'_> {
        Faults {
            page: self.page,
            log: &mut self.log,
        }
    }

    pub fn command(&self, program: &str) -> Command {
        let root = self.root();
        let mut command = Command::new(program);
        command
            .env_clear()
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", root.join("bin").display()),
            )
            .env("HOME", root.join("home"))
            .env("TMPDIR", root.join("tmp"))
            .env("USER", "sim")
            .env("SHELL", "/bin/sh")
            .env("LANG", "C.UTF-8")
            .env("TZ", "UTC")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("ROUNDUP_SIDECAR_DIR", root.join("sidecar"))
            .env(sim_page::ENV_PAGE, Self::place().join("page"))
            .env("LD_PRELOAD", &self.shim)
            .current_dir(root.join("home"));
        command
    }

    pub fn start(&mut self, command: &mut Command) -> io::Result<Running> {
        resident::lock_file(&self.shim);
        resident::lock_file(Path::new(command.get_program()));
        proc::prepare(command);
        let running = proc::start(command)?;
        self.started.push(running.pid);
        self.quiet.settle(self.page);
        self.inspect();
        Ok(running)
    }

    pub fn spawn(
        &mut self,
        program: &str,
        args: &[&str],
        env: &[(&str, &str)],
    ) -> io::Result<Running> {
        let name = Path::new(program)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        let log = File::create(
            self.logs()
                .join(format!("{name}.{}", self.started.len() + 1)),
        )?;
        let mut command = self.command(program);
        command.args(args).envs(env.iter().copied());
        command
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log);
        self.start(&mut command)
    }

    pub fn signal(&self, pid: i32, signal: i32) -> io::Result<()> {
        if unsafe { libc::kill(pid, signal) } == 0 {
            Ok(())
        } else {
            Err(Error::last_os_error())
        }
    }

    pub fn alive(&self, pid: i32) -> bool {
        proc::state(pid, pid).is_some_and(|state| state != b'Z' && state != b'X')
    }

    pub fn programs(&self) -> Vec<i32> {
        proc::pids()
    }

    pub fn kill_all(&mut self) {
        proc::kill_all();
        self.started.clear();
        self.exits.clear();
        self.quiet.forget();
        self.parked = None;
        for index in self.page.armed() {
            self.page.free_slot(index);
        }
    }

    pub fn sync(&self) -> io::Result<()> {
        power::settle(&self.root())
    }

    pub fn watch(&self, fd: RawFd) -> io::Result<()> {
        let mut event = libc::epoll_event {
            events: libc::EPOLLIN as u32,
            u64: fd as u64,
        };
        let (epoll, add) = (self.epoll.as_raw_fd(), libc::EPOLL_CTL_ADD);
        if unsafe { libc::epoll_ctl(epoll, add, fd, &raw mut event) } == 0 {
            Ok(())
        } else {
            Err(Error::last_os_error())
        }
    }

    pub fn unwatch(&self, fd: RawFd) -> io::Result<()> {
        let (epoll, none) = (self.epoll.as_raw_fd(), std::ptr::null_mut());
        if unsafe { libc::epoll_ctl(epoll, libc::EPOLL_CTL_DEL, fd, none) } == 0 {
            Ok(())
        } else {
            Err(Error::last_os_error())
        }
    }

    pub fn run_until(&mut self, deadline: Option<Duration>) -> Event {
        let deadline = deadline.map(|at| START + at.as_nanos() as u64);
        loop {
            let beat = self.page.pulse.fetch_add(1, SeqCst);
            self.quiet.settle(self.page);
            if beat % 4096 == 4095 && self.page.journal.load(SeqCst) != 0 {
                power::compact(&self.root(), self.page.mono.load(SeqCst))
                    .unwrap_or_else(|error| panic!("cannot shorten the journal: {error}"));
            }
            if beat.is_multiple_of(256) {
                self.inspect();
            }
            if self.page.unmodelled.load(SeqCst) != 0 {
                let mut text = [0; 128];
                let text = sim_page::get(&self.page.unmodelled_text, &mut text);
                panic!(
                    "the shim does not model this: {}",
                    String::from_utf8_lossy(text)
                );
            }
            self.log.drain(self.page);
            if self.page.power_lost.load(SeqCst) != 0 {
                self.kill_all();
                power::lose(
                    &self.root(),
                    self.page.mono.load(SeqCst),
                    self.seed ^ self.page.effects.load(SeqCst),
                )
                .unwrap_or_else(|error| panic!("cannot take back unsynced effects: {error}"));
                self.page.power_lost.store(0, SeqCst);
                return Event::PowerLoss;
            }
            if let Some(event) = self.ready() {
                return event;
            }
            if let Some(index) = Quiet::parked(self.page)
                && self.parked != Some(index)
            {
                self.parked = Some(index);
                let slot = &self.page.slots[index];
                return Event::Parked {
                    pid: slot.pid.load(SeqCst) as i32,
                    effect: slot.effect.load(SeqCst),
                };
            }
            let due = Quiet::earliest(self.page);
            let now = self.page.mono.load(SeqCst);
            match (due, deadline) {
                (due, Some(at)) if due.as_ref().is_none_or(|due| at <= due.at) => {
                    self.page.mono.store(now.max(at), SeqCst);
                    return Event::Time;
                }
                (Some(due), _) => {
                    let now = now.max(due.at);
                    self.page.mono.store(now, SeqCst);
                    let (pid, wait) = self.quiet.fire(self.page, &due);
                    self.note(&now.to_le_bytes());
                    self.note(&[pid as u8, wait as u8]);
                }
                _ => return Event::Stuck,
            }
        }
    }

    fn inspect(&self) {
        for pid in proc::pids() {
            let Ok(maps) = fs::read_to_string(format!("/proc/{pid}/maps")) else {
                continue;
            };
            resident::lock(&maps);
            assert!(
                maps.contains("sim_shim") || !self.alive(pid),
                "process {pid} runs without the shim: {}",
                fs::read_to_string(format!("/proc/{pid}/cmdline"))
                    .unwrap_or_default()
                    .replace('\0', " ")
            );
        }
    }

    fn ready(&mut self) -> Option<Event> {
        self.reap();
        if !self.exits.is_empty() {
            let (pid, status) = self.exits.remove(0);
            self.note(&[pid as u8, status as u8]);
            return Some(Event::Exit { pid, status });
        }
        let mut events = [libc::epoll_event { events: 0, u64: 0 }; 64];
        let count = unsafe { libc::epoll_wait(self.epoll.as_raw_fd(), events.as_mut_ptr(), 64, 0) };
        let mut fds: Vec<RawFd> = events[..count.max(0) as usize]
            .iter()
            .map(|event| event.u64 as RawFd)
            .collect();
        fds.sort_unstable();
        (!fds.is_empty()).then_some(Event::Ready(fds))
    }

    fn reap(&mut self) {
        loop {
            let mut status = 0;
            let pid = unsafe { libc::waitpid(-1, &raw mut status, libc::WNOHANG) };
            if pid <= 0 {
                break;
            }
            if let Some(index) = self.started.iter().position(|started| *started == pid) {
                self.started.swap_remove(index);
                self.exits.push((pid, status));
            }
        }
    }

    pub fn resume(&mut self) {
        self.parked = None;
        if let Some(index) = Quiet::parked(self.page) {
            let slot = &self.page.slots[index];
            slot.state.store(slot::FIRED, SeqCst);
            let (pid, tid) = (slot.pid.load(SeqCst), slot.tid.load(SeqCst));
            unsafe { libc::syscall(libc::SYS_tgkill, pid, tid, sim_page::WAKE) };
        }
    }

    pub fn note(&mut self, event: &[u8]) {
        self.log.hash = mix(self.log.hash, event);
    }

    pub const fn hash(&self) -> u64 {
        self.log.hash
    }

    pub fn disk_reads(&self) -> u64 {
        resident::disk_reads(&proc::pids()) - self.old_reads
    }

    pub const fn wakes(&self) -> &BTreeMap<Waker, u64> {
        &self.quiet.wakes
    }
}

impl Drop for World {
    fn drop(&mut self) {
        proc::kill_all();
        unsafe {
            libc::munmap(
                std::ptr::from_ref(self.page).cast_mut().cast(),
                size_of::<Page>(),
            )
        };
    }
}
