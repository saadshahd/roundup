//! The Models a vendor's CLI lists, read once per process in the background: an Adapter's
//! `models()` never waits on the vendor, and offers its built-in list until the read ends.

use std::ffi::OsString;
use std::io::Read;
use std::process::Stdio;
use std::sync::Mutex;
use std::time::Duration;

/// How long the vendor's `models` command may run before it is killed.
const BOUND: Duration = Duration::from_secs(10);

type Models = Vec<(String, String)>;

#[derive(Default)]
pub(crate) struct Offer {
    pub(crate) good: Option<Models>,
    pub(crate) failure: Option<String>,
}

impl Offer {
    pub(crate) fn record(&mut self, read: Result<Models, String>) {
        match read {
            Ok(models) => {
                self.good = Some(models);
                self.failure = None;
            }
            Err(reason) => self.failure = Some(reason),
        }
    }

    pub(crate) fn why_short(&self) -> String {
        match (&self.good, &self.failure) {
            (Some(_), _) => String::new(),
            (None, Some(reason)) => format!(
                "the list is the built-in stand-in: opencode models was not read ({reason})"
            ),
            (None, None) => "the list is the built-in stand-in: opencode models was not read \
                             (the read has not ended)"
                .to_owned(),
        }
    }
}

pub(crate) struct Listing {
    models: Mutex<Offer>,
    started: Mutex<bool>,
}

impl Listing {
    pub(crate) const fn new() -> Self {
        Self {
            models: Mutex::new(Offer {
                good: None,
                failure: None,
            }),
            started: Mutex::new(false),
        }
    }

    /// The list the background read found, once it has ended and named something. The first
    /// call starts the read: `bin` names the program and
    /// `parse` turns its `models` output into the list, `None` when it names nothing.
    pub(crate) fn discovered(
        &'static self,
        bin: fn() -> OsString,
        parse: fn(&str) -> Option<Models>,
    ) -> Option<Models> {
        let mut started = self
            .started
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !*started {
            *started = true;
            std::thread::spawn(move || {
                let read = run(&bin(), parse);
                self.models
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .record(read);
            });
        }
        self.models
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .good
            .clone()
    }

    pub(crate) fn why_short(&self) -> String {
        self.models
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .why_short()
    }
}

fn run(bin: &OsString, parse: fn(&str) -> Option<Models>) -> Result<Models, String> {
    let mut child = rpc::busy::command(bin)
        .arg("models")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| format!("could not start it: {err}"))?;
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| "it gave no output".to_owned())?;
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stdout.read_to_string(&mut text);
        let _ = sender.send(text);
    });
    let text = receiver.recv_timeout(BOUND).ok();
    // A read past its bound, or one that failed, is killed and reaped here.
    let _ = child.kill();
    let _ = child.wait();
    let text = text.ok_or_else(|| format!("it did not answer within {}s", BOUND.as_secs()))?;
    parse(&text).ok_or_else(|| "it listed no Model".to_owned())
}

#[cfg(test)]
mod tests {
    use super::run;
    use std::ffi::OsString;
    use std::os::unix::fs::PermissionsExt;

    /// AY17: a read that answers after 3 s, past the old 2 s bound, still lists its id.
    #[test]
    fn ay17_a_read_that_outlasts_two_seconds_still_lists_its_ids() {
        let dir = std::env::temp_dir().join(format!("ay17-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bin = dir.join("slow-models");
        std::fs::write(
            &bin,
            "#!/bin/sh\nsleep 3\nprintf 'claude-sonnet-5-5-medium\\n'\n",
        )
        .unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        let read = run(&OsString::from(&bin), |text: &str| {
            Some(vec![(text.trim().to_owned(), String::new())])
        });
        std::fs::remove_dir_all(&dir).unwrap();
        let listed = read.expect("the read ends before its bound");
        assert_eq!(listed[0].0, "claude-sonnet-5-5-medium");
    }
}
