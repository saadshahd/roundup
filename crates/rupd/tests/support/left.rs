#![allow(dead_code)]

use std::ffi::OsStr;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const MARKS: [&str; 3] = ["ROUNDUP_AGENT", "RUPD_SOCKET", "ROUNDUP_PROJECT_DATA"];

/// A `sleep` the guard can read: macOS hides the environment of its own signed programs, so there
/// it is an ad hoc signed copy in `dir`.
pub fn sleep(dir: &Path) -> PathBuf {
    if !cfg!(target_vendor = "apple") {
        return PathBuf::from("sleep");
    }
    let copy = dir.join("sleep");
    if !copy.is_file() {
        std::fs::copy("/bin/sleep", &copy).unwrap();
        let signed = Command::new("codesign")
            .args(["--force", "--sign", "-"])
            .arg(&copy)
            .output()
            .unwrap();
        assert!(signed.status.success(), "{signed:?}");
    }
    copy
}

/// A `sleep 600` its starter left: started from its own process group, so it is re-parented to the
/// init process, with `marks` as its only guard markers.
pub fn left(dir: &Path, marks: &[(&str, &OsStr)]) -> Left {
    let mut sh = Command::new("sh");
    sh.args([
        "-c",
        &format!(
            "'{}' 600 >/dev/null 2>&1 </dev/null & echo $!",
            sleep(dir).display()
        ),
    ])
    .process_group(0);
    for mark in MARKS {
        sh.env_remove(mark);
    }
    for (key, value) in marks {
        sh.env(key, value);
    }
    let out = sh.output().unwrap();
    assert!(out.status.success());
    Left(String::from_utf8_lossy(&out.stdout).trim().parse().unwrap())
}

pub struct Left(u32);

impl Left {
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
