#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use sim_page::{Class, Clock, Page, WAKE, action, fault, slot, when};
use std::ffi::CString;
use std::fs::{self, File};
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, Instant};

const HOUR: u64 = 3_600_000_000_000;

fn shim() -> PathBuf {
    let program = std::env::current_exe().unwrap();
    program
        .ancestors()
        .map(|above| above.join("libsim_shim.so"))
        .find(|path| path.is_file())
        .expect("libsim_shim.so above this test: run `cargo build -p sim-shim` first")
}

struct World {
    page: &'static Page,
    directory: tempfile::TempDir,
}

impl World {
    fn new(seed: u64) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("page");
        File::create(&path)
            .unwrap()
            .set_len(size_of::<Page>() as u64)
            .unwrap();
        let root = directory.path().join("root");
        fs::create_dir(&root).unwrap();
        let name = CString::new(path.to_str().unwrap()).unwrap();
        let page = unsafe { Page::map(&name) }.unwrap();
        page.mono.store(HOUR, SeqCst);
        page.wall_offset.store(1_700_000_000_000_000_000, SeqCst);
        page.seed.store(seed, SeqCst);
        page.cpus.store(2, SeqCst);
        sim_page::put(&page.root, root.to_str().unwrap().as_bytes());
        let shell = fs::canonicalize("/bin/sh").unwrap();
        let shell = shell.file_name().unwrap().as_encoded_bytes();
        sim_page::put(&page.target, shell);
        page.magic.store(sim_page::MAGIC, SeqCst);
        Self { page, directory }
    }

    fn root(&self) -> PathBuf {
        self.directory.path().join("root")
    }

    fn end_waits(&self) {
        for index in self.page.armed() {
            let slot = &self.page.slots[index];
            let state = slot.state.load(SeqCst);
            if state != slot::WAITING && state != slot::FIRED {
                continue;
            }
            let clock = Clock::from_u32(slot.clock.load(SeqCst));
            let due = self.page.to_mono(slot.deadline.load(SeqCst), clock);
            self.page.mono.fetch_max(due, SeqCst);
            slot.state.store(slot::FIRED, SeqCst);
            let (pid, tid) = (slot.pid.load(SeqCst), slot.tid.load(SeqCst));
            unsafe { libc::syscall(libc::SYS_tgkill, pid, tid, WAKE) };
        }
    }

    fn run(&self, script: &str) -> Output {
        let mut child = Command::new("/bin/sh")
            .args(["-c", script])
            .env("SIM_SHM", self.directory.path().join("page"))
            .env("LD_PRELOAD", shim())
            .current_dir(self.root())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        while child.try_wait().unwrap().is_none() {
            self.end_waits();
            std::thread::yield_now();
        }
        child.wait_with_output().unwrap()
    }

    fn arm(&self, what: u32, moment: u32) {
        let fault = &self.page.faults[0];
        fault.action.store(what, SeqCst);
        fault.when.store(moment, SeqCst);
        fault.classes.store(Class::Write.bit(), SeqCst);
        fault.at.store(1, SeqCst);
        sim_page::put(&fault.path, b"second");
        fault.state.store(fault::ARMED, SeqCst);
    }

    fn holds(&self, file: &str) -> Option<String> {
        fs::read_to_string(self.root().join(file)).ok()
    }
}

const WRITES: &str = "echo whole > first; echo whole > second; echo whole > third";

#[test]
fn sim1_an_hour_of_sleep_passes_at_once_and_every_program_reads_it() {
    let real = Instant::now();
    let output = World::new(1).run("date +%s; sleep 3600; date +%s");
    let text = String::from_utf8(output.stdout).unwrap();
    let times: Vec<u64> = text.lines().map(|line| line.parse().unwrap()).collect();
    assert_eq!(times, [1_700_003_600, 1_700_007_200]);
    assert!(real.elapsed() < Duration::from_mins(1));
}

#[test]
fn sim2_a_kill_stands_before_in_and_after_the_chosen_write() {
    for (moment, left) in [
        (when::BEFORE, ""),
        (when::DURING, "who"),
        (when::AFTER, "whole\n"),
    ] {
        let world = World::new(1);
        world.arm(action::KILL, moment);
        let output = world.run(WRITES);
        assert_eq!(output.status.signal(), Some(libc::SIGKILL));
        assert_eq!(world.holds("first").as_deref(), Some("whole\n"));
        assert_eq!(world.holds("second").as_deref(), Some(left));
        assert_eq!(world.holds("third"), None);
    }
}

#[test]
fn sim3_a_full_disk_refuses_the_chosen_write_and_no_other() {
    let world = World::new(1);
    world.page.faults[0]
        .errno
        .store(libc::ENOSPC as u32, SeqCst);
    world.page.faults[0].count.store(1, SeqCst);
    world.arm(action::ERRNO, when::BEFORE);
    let output = world.run(WRITES);
    assert!(!output.stderr.is_empty());
    let files = ["first", "second", "third"].map(|file| world.holds(file).unwrap());
    assert_eq!(files, ["whole\n", "", "whole\n"]);
}

#[test]
fn sim4_one_seed_gives_the_same_random_bytes() {
    let names = |seed| World::new(seed).run("mktemp -u; mktemp -u").stdout;
    assert_eq!(names(1), names(1));
    assert_ne!(names(1), names(2));
}
