use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use ghostty_vt::{
    ClipboardLocation, ClipboardWriteResult, ColorScheme, Effects, SemanticPromptEvent,
};

use crate::events::{ClipboardWriteEvent, ProgramStatusEvent};
use crate::render_hold::SettledScreen;

pub(crate) enum Signal {
    Reply(Vec<u8>),
    Title(String),
    Pwd(String),
    Prompt(SemanticPromptEvent),
    Status(ProgramStatusEvent),
    Clipboard(ClipboardWriteEvent),
}

#[derive(Clone, Default)]
pub(crate) struct SignalQueue(Arc<Mutex<Vec<Signal>>>);

impl SignalQueue {
    fn push(&self, signal: Signal) {
        match self.0.lock() {
            Ok(mut queue) => queue.push(signal),
            Err(poisoned) => poisoned.into_inner().push(signal),
        }
    }

    pub(crate) fn drain(&self) -> Vec<Signal> {
        match self.0.lock() {
            Ok(mut queue) => std::mem::take(&mut *queue),
            Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
        }
    }
}

#[derive(Clone)]
pub(crate) struct SchemeFlag(Arc<AtomicBool>);

impl SchemeFlag {
    pub(crate) fn new(scheme: ColorScheme) -> Self {
        Self(Arc::new(AtomicBool::new(scheme == ColorScheme::Dark)))
    }

    pub(crate) fn set(&self, scheme: ColorScheme) {
        self.0.store(scheme == ColorScheme::Dark, Ordering::Relaxed);
    }

    fn get(&self) -> ColorScheme {
        if self.0.load(Ordering::Relaxed) {
            ColorScheme::Dark
        } else {
            ColorScheme::Light
        }
    }
}

fn location_name(location: ClipboardLocation) -> &'static str {
    match location {
        ClipboardLocation::Standard | ClipboardLocation::Unnamed => "standard",
        ClipboardLocation::Selection => "selection",
        ClipboardLocation::Primary => "primary",
    }
}

pub(crate) fn build(queue: &SignalQueue, scheme: &SchemeFlag, capture: SettledScreen) -> Effects {
    let replies = queue.clone();
    let titles = queue.clone();
    let pwds = queue.clone();
    let prompts = queue.clone();
    let statuses = queue.clone();
    let clipboard = queue.clone();
    let scheme = scheme.clone();
    Effects {
        write_pty: Some(Box::new(move |bytes| {
            replies.push(Signal::Reply(bytes.to_vec()));
        })),
        title_changed: Some(Box::new(move |title| {
            titles.push(Signal::Title(title.to_owned()));
        })),
        pwd_changed: Some(Box::new(move |pwd| {
            pwds.push(Signal::Pwd(pwd.to_owned()));
        })),
        semantic_prompt: Some(Box::new(move |event| {
            prompts.push(Signal::Prompt(event));
        })),
        program_status: Some(Box::new(move |status| {
            statuses.push(Signal::Status(ProgramStatusEvent::from(status)));
        })),
        clipboard_write: Some(Box::new(move |request| {
            let (mime, data) = request.contents().into_iter().next().unwrap_or_default();
            clipboard.push(Signal::Clipboard(ClipboardWriteEvent {
                location: location_name(request.location()).to_owned(),
                mime,
                data,
            }));
            (ClipboardWriteResult::Success, false)
        })),
        color_scheme: Some(Box::new(move || Some(scheme.get()))),
        render_hold: Some(Box::new(move |hold| capture.on_hold(&hold))),
        ..Effects::default()
    }
}
