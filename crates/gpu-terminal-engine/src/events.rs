use ghostty_vt::{ProgramStatus, ProgramStatusKind, ProgramStatusState};
use gpu_terminal_host::contract::{PrintedLink, ScrollRange, TerminalEvent, ViewRows};
use serde::{Deserialize, Serialize};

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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardWriteEvent {
    pub location: String,
    pub mime: String,
    pub data: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HoverSegment {
    pub row: usize,
    pub start_col: usize,
    pub end_col: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkHover {
    pub segments: Vec<HoverSegment>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum TerminalEngineEvent {
    Input { bytes: Vec<u8>, user_input: bool },
    Link(PrintedLink),
    HoverLink(Option<LinkHover>),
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
            Self::HoverLink(_)
            | Self::Title(_)
            | Self::Pwd(_)
            | Self::ProgramStatus(_)
            | Self::ClipboardWrite(_) => None,
        }
    }
}
