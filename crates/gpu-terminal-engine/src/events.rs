//! High-level engine event types and the `ghostty_vt::Effects` bus that produces them.

use std::sync::{Arc, Mutex};

use ghostty_vt::{
    ClipboardLocation, ClipboardWriteResult, ColorScheme, Effects, ProgramStatus,
    ProgramStatusKind, ProgramStatusState, SemanticPromptEvent, UnknownSequence,
};
use gpu_terminal_host::contract::{PrintedLink, ScrollRange, TerminalEvent, ViewRows};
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
    Input { bytes: Vec<u8>, user_input: bool },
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
            Self::Title(_) | Self::Pwd(_) | Self::ProgramStatus(_) | Self::ClipboardWrite(_) => {
                None
            }
        }
    }
}

pub(crate) type ClipboardReadProvider =
    Arc<dyn Fn(&[String]) -> Option<Vec<(String, Vec<u8>)>> + Send + Sync>;

/// Buffer collecting every `ghostty_vt::Effects` callback output until `drain_effects`.
pub(crate) struct EffectsBuffer {
    pub(crate) pty_replies: Vec<(Vec<u8>, bool)>,
    pub(crate) titles: Vec<String>,
    pub(crate) pwds: Vec<String>,
    pub(crate) semantic_prompts: Vec<SemanticPromptEvent>,
    pub(crate) program_statuses: Vec<ProgramStatus>,
    pub(crate) unknown_sequences: Vec<UnknownSequence>,
    pub(crate) clipboard_writes: Vec<ClipboardWriteEvent>,
    pub(crate) clipboard_read_provider: Option<ClipboardReadProvider>,
    pub(crate) color_scheme: ColorScheme,
    pub(crate) in_paste: bool,
}

impl Default for EffectsBuffer {
    fn default() -> Self {
        Self {
            pty_replies: Vec::new(),
            titles: Vec::new(),
            pwds: Vec::new(),
            semantic_prompts: Vec::new(),
            program_statuses: Vec::new(),
            unknown_sequences: Vec::new(),
            clipboard_writes: Vec::new(),
            clipboard_read_provider: None,
            color_scheme: ColorScheme::Dark,
            in_paste: false,
        }
    }
}

pub(crate) fn build_effects(bus: Arc<Mutex<EffectsBuffer>>) -> Effects {
    let pty_bus = Arc::clone(&bus);
    let title_bus = Arc::clone(&bus);
    let pwd_bus = Arc::clone(&bus);
    let prompt_bus = Arc::clone(&bus);
    let status_bus = Arc::clone(&bus);
    let unknown_bus = Arc::clone(&bus);
    let clip_write_bus = Arc::clone(&bus);
    let clip_read_bus = Arc::clone(&bus);
    let scheme_bus = bus;

    Effects {
        write_pty: Some(Box::new(move |data| {
            if let Ok(mut guard) = pty_bus.lock() {
                let in_paste = guard.in_paste;
                guard.pty_replies.push((data.to_vec(), in_paste));
            }
        })),
        title_changed: Some(Box::new(move |title| {
            if let Ok(mut guard) = title_bus.lock() {
                guard.titles.push(title.to_owned());
            }
        })),
        pwd_changed: Some(Box::new(move |pwd| {
            if let Ok(mut guard) = pwd_bus.lock() {
                guard.pwds.push(pwd.to_owned());
            }
        })),
        semantic_prompt: Some(Box::new(move |ev| {
            if let Ok(mut guard) = prompt_bus.lock() {
                guard.semantic_prompts.push(ev);
            }
        })),
        program_status: Some(Box::new(move |status| {
            if let Ok(mut guard) = status_bus.lock() {
                guard.program_statuses.push(status);
            }
        })),
        unknown_sequence: Some(Box::new(move |seq| {
            if let Ok(mut guard) = unknown_bus.lock() {
                guard.unknown_sequences.push(seq);
            }
        })),
        clipboard_write: Some(Box::new(move |req| {
            let location = match req.location() {
                ClipboardLocation::Standard => "standard",
                ClipboardLocation::Selection => "selection",
                ClipboardLocation::Primary => "primary",
            };
            let (mime, data) = req
                .contents()
                .into_iter()
                .next()
                .unwrap_or_else(|| ("text/plain".to_owned(), Vec::new()));
            if let Ok(mut guard) = clip_write_bus.lock() {
                guard.clipboard_writes.push(ClipboardWriteEvent {
                    location: location.to_owned(),
                    mime,
                    data,
                });
            }
            (ClipboardWriteResult::Success, false)
        })),
        clipboard_read: Some(Box::new(move |req| {
            let provider = clip_read_bus
                .lock()
                .ok()
                .and_then(|g| g.clipboard_read_provider.clone());
            let mimes = req.mimes();
            provider.and_then(|f| f(&mimes))
        })),
        color_scheme: Some(Box::new(move || {
            scheme_bus.lock().ok().map(|g| g.color_scheme)
        })),
    }
}
