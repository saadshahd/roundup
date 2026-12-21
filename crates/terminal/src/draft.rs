use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Draft {
    Clear,
    Open,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    Draft,
    Quiet(Duration),
}

const CLEAR: u64 = 0;
const OPEN: u64 = 1;
const ENTERED: u64 = 2;
const UNKNOWN: u64 = 3;
const KIND: u64 = 0b11;

pub(crate) struct Line {
    epoch: Instant,
    state: AtomicU64,
}

impl Line {
    pub(crate) fn new(draft: Draft) -> Self {
        Self {
            epoch: Instant::now(),
            state: AtomicU64::new(match draft {
                Draft::Clear => CLEAR,
                Draft::Open => OPEN,
                Draft::Unknown => UNKNOWN,
            }),
        }
    }

    pub(crate) fn key(&self, entered: bool) -> bool {
        let at = (self.epoch.elapsed().as_nanos() as u64).saturating_add(1) << 2;
        let was = self
            .state
            .swap(at | if entered { ENTERED } else { OPEN }, Ordering::AcqRel);
        !matches!(was & KIND, OPEN | ENTERED)
    }

    pub(crate) fn submitted(&self) -> bool {
        self.state
            .try_update(Ordering::AcqRel, Ordering::Acquire, |state| {
                (state & KIND == ENTERED).then_some(state & !KIND)
            })
            .is_ok()
    }

    pub(crate) fn clear(&self) -> bool {
        self.state.fetch_and(!KIND, Ordering::AcqRel) & KIND != CLEAR
    }

    pub(crate) fn draft(&self) -> Draft {
        match self.state.load(Ordering::Acquire) & KIND {
            CLEAR => Draft::Clear,
            UNKNOWN => Draft::Unknown,
            _ => Draft::Open,
        }
    }

    pub(crate) fn last_key(&self) -> Option<Instant> {
        let at = self.state.load(Ordering::Acquire) >> 2;
        (at != 0).then(|| self.epoch + Duration::from_nanos(at - 1))
    }

    pub(crate) fn wait(&self, now: Instant, quiet: Duration) -> Option<Wait> {
        if self.draft() != Draft::Clear {
            return Some(Wait::Draft);
        }
        let since = now.saturating_duration_since(self.last_key()?);
        (since < quiet).then(|| Wait::Quiet(quiet - since))
    }
}

pub(crate) fn typed(bytes: &[u8]) -> Option<bool> {
    let mut seen = Seen::default();
    vte::Parser::new().advance(&mut seen, bytes);
    if seen.key {
        Some(seen.entered)
    } else {
        (!seen.report && !bytes.is_empty()).then_some(false)
    }
}

#[derive(Default)]
struct Seen {
    key: bool,
    report: bool,
    entered: bool,
}

impl Seen {
    fn key(&mut self, entered: bool) {
        self.key = true;
        self.entered = entered;
    }
}

impl vte::Perform for Seen {
    fn print(&mut self, _: char) {
        self.key(false);
    }

    fn execute(&mut self, byte: u8) {
        self.key(byte == b'\r');
    }

    fn esc_dispatch(&mut self, marks: &[u8], _: bool, byte: u8) {
        if byte != b'\\' || !marks.is_empty() {
            self.key(false);
        }
    }

    fn csi_dispatch(&mut self, _: &vte::Params, marks: &[u8], _: bool, action: char) {
        let report = match action {
            'M' | 'm' => marks == b"<",
            'I' | 'O' => marks.is_empty(),
            'R' | 'n' | 't' => true,
            'y' => marks.contains(&b'$'),
            'c' | 'u' => marks.first().is_some_and(|mark| b"?>".contains(mark)),
            _ => false,
        };
        if report {
            self.report = true;
        } else {
            self.key(false);
        }
    }

    fn osc_dispatch(&mut self, _: &[&[u8]], _: bool) {
        self.report = true;
    }

    fn hook(&mut self, _: &vte::Params, _: &[u8], _: bool, _: char) {
        self.report = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tg3_count_ignores_reports() {
        let line = Line::new(Draft::Clear);
        for report in [
            &b"\x1b[<0;12;5M\x1b[<0;12;5m"[..],
            b"\x1b[I",
            b"\x1b[O",
            b"\x1b[24;80R",
            b"\x1b[?62;22c",
            b"\x1b]11;rgb:0000/0000/0000\x1b\\",
        ] {
            if let Some(entered) = typed(report) {
                line.key(entered);
            }
        }
        assert_eq!(line.draft(), Draft::Clear);
        assert_eq!(line.last_key(), None);
        for key in [
            &b"a"[..],
            b"\x1b",
            b"\x1b[A",
            b"\x1b[200~pasted\x1b[201~",
            "é".as_bytes(),
        ] {
            assert_eq!(typed(key), Some(false), "{key:?}");
        }
        assert_eq!(typed(b"ls\r"), Some(true));
    }

    #[test]
    fn tg4_reset_on_confirmed_submit_only() {
        let line = Line::new(Draft::Clear);
        assert!(line.key(false));
        for key in [&b"\x1b"[..], b"\x03", b"\x15"] {
            line.key(typed(key).unwrap());
            assert!(!line.submitted(), "{key:?}");
        }
        line.key(typed(b"\r").unwrap());
        line.key(typed(b"x").unwrap());
        assert!(!line.submitted(), "a key after Enter");
        assert_eq!(line.draft(), Draft::Open);
        line.key(typed(b"\r").unwrap());
        assert!(line.submitted());
        assert_eq!(line.draft(), Draft::Clear);
        assert!(line.last_key().is_some());
        let restarted = Line::new(Draft::Unknown);
        assert!(!restarted.submitted());
        assert_eq!(restarted.draft(), Draft::Unknown);
    }

    #[test]
    fn tg15_send_now_clears_the_draft_and_keeps_the_quiet_gate() {
        let quiet = Duration::from_secs(3);
        let line = Line::new(Draft::Clear);
        line.key(false);
        let key = line.last_key().unwrap();
        assert!(line.clear());
        assert_eq!(line.draft(), Draft::Clear);
        assert_eq!(line.last_key(), Some(key));
        assert_eq!(line.wait(key, quiet), Some(Wait::Quiet(quiet)));
        assert_eq!(line.wait(key + quiet, quiet), None);
        assert!(!line.clear());
        let restarted = Line::new(Draft::Unknown);
        assert!(restarted.clear());
        assert_eq!(restarted.wait(Instant::now(), quiet), None);
    }

    #[test]
    fn tg2_gate_each_condition() {
        let quiet = Duration::from_secs(3);
        let line = Line::new(Draft::Clear);
        assert_eq!(line.wait(Instant::now(), quiet), None);
        line.key(false);
        assert_eq!(line.wait(Instant::now(), quiet), Some(Wait::Draft));
        line.key(true);
        line.submitted();
        let key = line.last_key().unwrap();
        assert_eq!(line.wait(key, quiet), Some(Wait::Quiet(quiet)));
        let later = key + Duration::from_secs(2);
        assert_eq!(
            line.wait(later, quiet),
            Some(Wait::Quiet(Duration::from_secs(1)))
        );
        assert_eq!(line.wait(key + quiet, quiet), None);
        let now = Instant::now();
        assert_eq!(
            Line::new(Draft::Unknown).wait(now, quiet),
            Some(Wait::Draft)
        );
        assert_eq!(Line::new(Draft::Open).wait(now, quiet), Some(Wait::Draft));
        assert_eq!(Line::new(Draft::Clear).wait(now, quiet), None);
    }
}
