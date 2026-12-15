//! Engine-level events and OSC reply decoding: what the backend reports upward, and how
//! raw PTY replies and fallback OSC 7501 bodies are classified, located, and parsed.

use ghostty_vt::{ProgramStatus, ProgramStatusKind, ProgramStatusState};
use gpu_terminal_host::contract::{PrintedLink, ScrollRange, TerminalEvent, ViewRows};
use gpu_terminal_host::daemon_replies::{self, Reply, TerminalQuery};
use serde::{Deserialize, Serialize};

/// Program status report parsed from OSC 7501.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgramStatusEvent {
    pub state: String,
    pub kind: String,
    pub progress: Option<u8>,
    pub id: String,
    pub app: String,
    pub title: String,
    pub message: String,
}

impl From<ProgramStatus> for ProgramStatusEvent {
    fn from(status: ProgramStatus) -> Self {
        let state = match status.state {
            ProgramStatusState::Idle => "idle",
            ProgramStatusState::Working => "working",
            ProgramStatusState::Done => "done",
            ProgramStatusState::Blocked => "blocked",
            ProgramStatusState::Error => "error",
            ProgramStatusState::Clear => "clear",
        };
        let kind = match status.kind {
            ProgramStatusKind::None => "none",
            ProgramStatusKind::Permission => "permission",
            ProgramStatusKind::Question => "question",
            ProgramStatusKind::Auth => "auth",
        };
        Self {
            state: state.to_owned(),
            kind: kind.to_owned(),
            progress: status.progress,
            id: status.id,
            app: status.app,
            title: status.title,
            message: status.message,
        }
    }
}

/// Clipboard write request raised by OSC 52 / OSC 5522.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardWriteEvent {
    pub location: String,
    pub mime: String,
    pub data: Vec<u8>,
}

/// High-level events emitted by the native GPU terminal engine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum TerminalEngineEvent {
    Input {
        bytes: Vec<u8>,
        user_input: bool,
    },
    Link(PrintedLink),
    Frame,
    Rows(ViewRows),
    Scroll(ScrollRange),
    Focus(bool),
    Title(String),
    Pwd(String),
    ProgramStatus(ProgramStatusEvent),
    ClipboardWrite(ClipboardWriteEvent),
}

impl TerminalEngineEvent {
    /// Convert into a frozen Wave 1 `gpu_terminal_host::contract::TerminalEvent`, if applicable.
    #[must_use]
    pub fn to_host_event(&self) -> Option<TerminalEvent> {
        match self {
            Self::Input { bytes, user_input } => Some(TerminalEvent::Input {
                bytes: bytes.clone(),
                user_input: *user_input,
            }),
            Self::Link(printed) => Some(TerminalEvent::Link {
                printed: printed.clone(),
            }),
            Self::Frame => Some(TerminalEvent::Frame),
            Self::Rows(rows) => Some(TerminalEvent::Rows(*rows)),
            Self::Scroll(_) => Some(TerminalEvent::Scroll),
            Self::Focus(focused) => Some(TerminalEvent::Focus(*focused)),
            Self::Title(_)
            | Self::Pwd(_)
            | Self::ProgramStatus(_)
            | Self::ClipboardWrite(_) => None,
        }
    }
}

pub(super) fn contains_osc_introducer(bytes: &[u8]) -> bool {
    let mut prev_esc = false;
    for &b in bytes {
        if b == 0x9d || (prev_esc && b == b']') {
            return true;
        }
        prev_esc = b == 0x1b;
    }
    false
}

/// Filter `libghostty-vt` `write_pty` replies through `gpu_terminal_host::daemon_replies`
/// so roundup never double-replies to DA1, XTVERSION, or OSC 10/11 queries.
pub(super) fn should_forward_pty_reply(bytes: &[u8]) -> bool {
    let Some(query) = classify_pty_reply(bytes) else {
        return true;
    };
    daemon_replies::decide(&query) == Reply::Forward
}

pub(super) fn classify_pty_reply(bytes: &[u8]) -> Option<TerminalQuery> {
    // DA1 reply: `ESC [ ? <params> c`
    if bytes.starts_with(b"\x1b[?") && bytes.last() == Some(&b'c') {
        return Some(TerminalQuery::Csi {
            prefix: None,
            params: String::new(),
            final_byte: 'c',
        });
    }
    // XTVERSION reply: `ESC P > | ... ST`
    if bytes.starts_with(b"\x1bP>|") {
        return Some(TerminalQuery::Csi {
            prefix: Some('>'),
            params: "0".to_owned(),
            final_byte: 'q',
        });
    }
    // OSC 10 foreground color query reply: `ESC ] 10 ; ...`
    if bytes.starts_with(b"\x1b]10;") {
        return Some(TerminalQuery::Osc {
            code: 10,
            data: "?".to_owned(),
        });
    }
    // OSC 11 background color query reply: `ESC ] 11 ; ...`
    if bytes.starts_with(b"\x1b]11;") {
        return Some(TerminalQuery::Osc {
            code: 11,
            data: "?".to_owned(),
        });
    }
    None
}

pub(super) fn extract_fallback_osc_7501(slice: &[u8]) -> Option<ProgramStatusEvent> {
    // Locate the trailing `ESC ] 7501;` (or 8-bit `0x9d 7501;`) in `slice`.
    let marker = b"7501;";
    let pos = slice
        .windows(marker.len())
        .rposition(|w| w == marker)?;
    let has_osc_intro = (pos >= 2 && slice.get(pos - 2..pos) == Some(b"\x1b]"))
        || (pos >= 1 && slice.get(pos - 1) == Some(&0x9d));
    if !has_osc_intro {
        return None;
    }
    let body_bytes = slice.get(pos + marker.len()..)?;
    let trimmed = if body_bytes.ends_with(b"\x1b\\") {
        body_bytes.get(..body_bytes.len().saturating_sub(2))?
    } else if body_bytes.ends_with(b"\x07") || body_bytes.ends_with(&[0x9c]) {
        body_bytes.get(..body_bytes.len().saturating_sub(1))?
    } else {
        body_bytes
    };
    parse_osc_7501_fallback(&String::from_utf8_lossy(trimmed))
}

pub(super) fn parse_osc_7501_fallback(body: &str) -> Option<ProgramStatusEvent> {
    let mut state = String::new();
    let mut kind = "none".to_owned();
    let mut progress = None;
    let mut id = String::new();
    let mut app = String::new();
    let mut title = String::new();
    let mut message = String::new();

    for token in body.split([';', ':']) {
        let Some((k, v)) = token.split_once('=') else {
            continue;
        };
        match k {
            "state" => state = v.to_owned(),
            "kind" => kind = v.to_owned(),
            "progress" => progress = v.parse::<u8>().ok(),
            "id" => id = v.to_owned(),
            "app" => app = v.to_owned(),
            "title" | "label" => title = decode_percent_basic(v),
            "msg" | "message" => message = decode_percent_basic(v),
            _ => {}
        }
    }
    if state.is_empty() {
        return None;
    }
    Some(ProgramStatusEvent {
        state,
        kind,
        progress,
        id,
        app,
        title,
        message,
    })
}

fn decode_percent_basic(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes.get(i) == Some(&b'%')
            && let (Some(&hi), Some(&lo)) = (bytes.get(i + 1), bytes.get(i + 2))
            && let (Some(h), Some(l)) = (hex_nibble(hi), hex_nibble(lo))
        {
            out.push((h << 4) | l);
            i += 3;
            continue;
        }
        if let Some(&b) = bytes.get(i) {
            out.push(b);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
