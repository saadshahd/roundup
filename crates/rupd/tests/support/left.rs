#![allow(dead_code)]

use std::ffi::OsStr;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const MARKS: [&str; 3] = ["ROUNDUP_AGENT", "RUPD_SOCKET", "ROUNDUP_PROJECT_DATA"];

pub fn sleep(dir: &Path) -> PathBuf {
    if !cfg!(target_vendor = "apple") {
        return PathBuf::from("sleep");
    }
    named(dir, "/bin/sleep", "sleep")
}

pub fn named(dir: &Path, program: &str, name: &str) -> PathBuf {
    let copy = dir.join(name);
    if copy.is_file() {
        return copy;
    }
    std::fs::copy(program, &copy).unwrap();
    if cfg!(target_vendor = "apple") {
        let signed = Command::new("codesign")
            .args(["--force", "--sign", "-"])
            .arg(&copy)
            .output()
            .unwrap();
        assert!(signed.status.success(), "{signed:?}");
    }
    copy
}

pub fn left(dir: &Path, marks: &[(&str, &OsStr)]) -> Left {
    left_program(&sleep(dir), &["600".as_ref()], marks)
}

pub fn left_program(program: &Path, args: &[&OsStr], env: &[(&str, &OsStr)]) -> Left {
    let mut sh = Command::new("sh");
    sh.args(["-c", "\"$0\" \"$@\" >/dev/null 2>&1 </dev/null & echo $!"])
        .arg(program)
        .args(args)
        .process_group(0);
    for mark in MARKS {
        sh.env_remove(mark);
    }
    for (key, value) in env {
        sh.env(key, value);
    }
    let out = sh.output().unwrap();
    assert!(out.status.success());
    Left(String::from_utf8_lossy(&out.stdout).trim().parse().unwrap())
}

pub struct Left(pub u32);

impl Left {
    pub fn is(&self, name: &str) -> bool {
        let ps = Command::new("ps")
            .args(["-o", "comm=", "-p", &self.0.to_string()])
            .output()
            .unwrap();
        Path::new(String::from_utf8_lossy(&ps.stdout).trim()).file_name() == Some(name.as_ref())
    }

    pub fn runs(&self) -> bool {
        Command::new("kill")
            .args(["-0", &self.0.to_string()])
            .status()
            .unwrap()
            .success()
    }
}

impl Drop for Left {
    fn drop(&mut self) {
        let _ = Command::new("kill")
            .args(["-9", &self.0.to_string()])
            .status();
    }
}
