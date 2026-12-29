use std::ffi::OsString;
use std::io::Read;
use std::process::Stdio;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub(crate) const BOUND: Duration = Duration::from_secs(30);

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

    pub(crate) fn drop_id(&mut self, id: &str) -> bool {
        let Some(models) = self.good.as_mut() else {
            return false;
        };
        let before = models.len();
        models.retain(|(own, _)| own != id);
        let dropped = models.len() != before;
        if models.is_empty() {
            self.good = None;
        }
        dropped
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

const RETRY_GAP: Duration = Duration::from_secs(30);
const REFRESH_GAP: Duration = Duration::from_secs(600);

static SAVE_DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

pub(crate) fn keep_in(dir: &std::path::Path) {
    let _ = SAVE_DIR.set(dir.to_path_buf());
}

fn parse_saved(text: &str) -> Option<Models> {
    let models: Models = text
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(id, label)| (id.to_owned(), label.to_owned()))
        .collect();
    (!models.is_empty()).then_some(models)
}

fn render_saved(models: &Models) -> String {
    models
        .iter()
        .map(|(id, label)| format!("{id}\t{label}\n"))
        .collect()
}

pub(crate) fn save(path: &std::path::Path, models: &Models) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, render_saved(models));
}

pub(crate) fn load(path: &std::path::Path) -> Option<Models> {
    parse_saved(&std::fs::read_to_string(path).ok()?)
}

pub(crate) fn due(
    in_flight: bool,
    since_last: Option<Duration>,
    has_good: bool,
    gap: (Duration, Duration),
) -> bool {
    if in_flight {
        return false;
    }
    match since_last {
        None => true,
        Some(elapsed) => elapsed >= if has_good { gap.1 } else { gap.0 },
    }
}

#[derive(Default)]
struct Run {
    in_flight: bool,
    last: Option<Instant>,
    loaded: bool,
    refused: Vec<String>,
}

pub(crate) struct Listing {
    models: Mutex<Offer>,
    run: Mutex<Run>,
    file: &'static str,
}

impl Listing {
    pub(crate) const fn new(file: &'static str) -> Self {
        Self {
            models: Mutex::new(Offer {
                good: None,
                failure: None,
            }),
            run: Mutex::new(Run {
                in_flight: false,
                last: None,
                loaded: false,
                refused: Vec::new(),
            }),
            file,
        }
    }

    pub(crate) fn discovered(
        &'static self,
        bin: fn() -> OsString,
        parse: fn(&str) -> Option<Models>,
    ) -> Option<Models> {
        let saved = SAVE_DIR.get().map(|dir| dir.join(self.file));
        let mut run = self
            .run
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !run.loaded {
            if let Some(kept) = saved.as_deref().and_then(load) {
                let mut offer = self
                    .models
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                offer.good.get_or_insert(kept);
            }
            run.loaded = saved.is_some();
        }
        let has_good = self
            .models
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .good
            .is_some();
        if due(
            run.in_flight,
            run.last.map(|at| at.elapsed()),
            has_good,
            (RETRY_GAP, REFRESH_GAP),
        ) {
            run.in_flight = true;
            run.last = Some(Instant::now());
            crate::lane::thread("model-listing", move || {
                let read = run_read(&bin(), parse);
                self.finish(read, saved.as_deref());
            });
        }
        drop(run);
        self.models
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .good
            .clone()
    }

    fn finish(&self, read: Result<Models, String>, saved: Option<&std::path::Path>) {
        let refused = std::mem::take(
            &mut self
                .run
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .refused,
        );
        let read = read.and_then(|mut models| {
            models.retain(|(id, _)| !refused.contains(id));
            if models.is_empty() {
                Err("it listed no Model".to_owned())
            } else {
                Ok(models)
            }
        });
        if let (Ok(models), Some(path)) = (&read, saved) {
            save(path, models);
        }
        self.models
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .record(read);
        self.run
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .in_flight = false;
    }

    #[cfg(test)]
    pub(crate) fn read_started(&self) {
        let mut run = self
            .run
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        run.in_flight = true;
        run.last = Some(Instant::now());
    }

    #[cfg(test)]
    pub(crate) fn read_ended(&self, read: Result<Models, String>) {
        self.finish(read, None);
    }

    #[cfg(test)]
    pub(crate) fn offered(&self) -> Option<Models> {
        self.models
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .good
            .clone()
    }

    #[cfg(test)]
    pub(crate) fn read_due(&self) -> bool {
        let run = self
            .run
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        due(
            run.in_flight,
            run.last.map(|at| at.elapsed()),
            true,
            (RETRY_GAP, REFRESH_GAP),
        )
    }

    pub(crate) fn refuse(&self, id: &str) {
        let kept = self
            .models
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .drop_id(id);
        if kept && let Some(dir) = SAVE_DIR.get() {
            let models = self
                .models
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .good
                .clone()
                .unwrap_or_default();
            save(&dir.join(self.file), &models);
        }
        let mut run = self
            .run
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if run.in_flight {
            run.refused.push(id.to_owned());
        }
        run.last = None;
    }

    pub(crate) fn why_short(&self) -> String {
        self.models
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .why_short()
    }
}

fn run_read(bin: &OsString, parse: fn(&str) -> Option<Models>) -> Result<Models, String> {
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
    crate::lane::thread("model-listing-read", move || {
        let mut text = String::new();
        let _ = stdout.read_to_string(&mut text);
        let _ = sender.send(text);
    });
    let text = receiver.recv_timeout(BOUND).ok();
    let _ = child.kill();
    let _ = child.wait();
    let text = text.ok_or_else(|| format!("it did not answer within {}s", BOUND.as_secs()))?;
    parse(&text).ok_or_else(|| "it listed no Model".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAP: (Duration, Duration) = (Duration::from_secs(30), Duration::from_secs(600));

    #[test]
    fn rd10550a_a_timed_out_reread_keeps_the_last_good_list() {
        let mut offer = Offer::default();
        let list = vec![("a/b".to_owned(), "a/b".to_owned())];
        offer.record(Ok(list.clone()));
        offer.record(Err("it did not answer within 10s".to_owned()));
        assert_eq!(offer.good, Some(list));
        assert!(offer.why_short().is_empty());
    }

    #[test]
    fn rd10550a_a_failed_first_read_is_retried_after_the_gap() {
        let soon = Some(Duration::from_secs(5));
        let later = Some(Duration::from_secs(31));
        assert!(due(false, None, false, GAP));
        assert!(!due(false, soon, false, GAP));
        assert!(due(false, later, false, GAP));
        assert!(!due(true, later, false, GAP));
        assert!(!due(false, later, true, GAP));
    }

    #[test]
    fn rd10550a_the_last_good_list_is_offered_after_a_restart() {
        let dir = std::env::temp_dir().join(format!("rd10550a-{}", std::process::id()));
        let path = dir.join("opencode-models.tsv");
        let list = vec![("a/b".to_owned(), "A B".to_owned())];
        save(&path, &list);
        assert_eq!(load(&path), Some(list));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn ay31_a_dropped_id_leaves_the_list_and_an_emptied_list_is_none() {
        let mut offer = Offer::default();
        offer.record(Ok(vec![
            ("a".to_owned(), "A".to_owned()),
            ("b".to_owned(), "B".to_owned()),
        ]));
        assert!(offer.drop_id("a"));
        assert!(!offer.drop_id("a"));
        assert_eq!(offer.good, Some(vec![("b".to_owned(), "B".to_owned())]));
        assert!(offer.drop_id("b"));
        assert_eq!(offer.good, None);
    }

    #[test]
    fn ay24_the_last_good_read_survives_a_restart() {
        let dir = std::env::temp_dir().join(format!("ay24-{}", std::process::id()));
        let path = dir.join("agy-models.tsv");
        let list = vec![(
            "gemini-4-neon-high".to_owned(),
            "Gemini 4 Neon (High)".to_owned(),
        )];
        save(&path, &list);
        assert_eq!(load(&path), Some(list));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
