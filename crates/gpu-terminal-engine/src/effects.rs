use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use ghostty_vt::{
    ClipboardLocation, ClipboardWrite, ClipboardWriteResult, ColorScheme, Effects,
    SemanticPromptEvent,
};

use crate::events::ProgramStatusEvent;
use crate::render_hold::SettledScreen;

pub(crate) enum Signal {
    Reply(Vec<u8>),
    Title(String),
    Pwd(String),
    Prompt(SemanticPromptEvent),
    Status(ProgramStatusEvent),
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

pub type ClipboardWriter = Box<dyn FnMut(&str) -> bool + Send>;

const COPY_MAX_ENCODED: usize = 10_000_000;

const OSC_5522_WRITE: &[u8] = b"\x1b]5522;type=w";

#[derive(Clone, Default)]
pub(crate) struct ProgramCopies {
    writer: Arc<Mutex<Option<ClipboardWriter>>>,
    in_5522: Arc<AtomicBool>,
}

impl ProgramCopies {
    pub(crate) fn set_writer(&self, writer: ClipboardWriter) {
        *self.writer.lock().unwrap_or_else(PoisonError::into_inner) = Some(writer);
    }

    /// A 5522 write that names no clipboard means the standard one, while an OSC 52 write that
    /// names none is refused, and the library reports both as `Unnamed`.
    pub(crate) fn expect_from(&self, output: &[u8]) {
        if memchr::memmem::find(output, OSC_5522_WRITE).is_some() {
            self.in_5522.store(true, Ordering::Relaxed);
        }
    }

    fn write(&self, request: &ClipboardWrite<'_>) -> ClipboardWriteResult {
        let in_5522 = self.in_5522.swap(false, Ordering::Relaxed);
        match request.location() {
            ClipboardLocation::Standard => {}
            ClipboardLocation::Unnamed if in_5522 => {}
            _ => return ClipboardWriteResult::Unsupported,
        }
        let Some((_, data)) = request
            .contents()
            .into_iter()
            .find(|(mime, _)| mime.starts_with("text/plain"))
        else {
            return ClipboardWriteResult::Unsupported;
        };
        if data.is_empty() || data.len().div_ceil(3).saturating_mul(4) > COPY_MAX_ENCODED {
            return ClipboardWriteResult::Denied;
        }
        let mut writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        match writer
            .as_mut()
            .map(|write| write(&String::from_utf8_lossy(&data)))
        {
            Some(true) => ClipboardWriteResult::Success,
            Some(false) => ClipboardWriteResult::IoError,
            None => ClipboardWriteResult::Unsupported,
        }
    }
}

pub(crate) fn build(
    queue: &SignalQueue,
    copies: &ProgramCopies,
    scheme: &SchemeFlag,
    capture: SettledScreen,
) -> Effects {
    let replies = queue.clone();
    let titles = queue.clone();
    let pwds = queue.clone();
    let prompts = queue.clone();
    let statuses = queue.clone();
    let copies = copies.clone();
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
        clipboard_write: Some(Box::new(move |request| (copies.write(request), false))),
        color_scheme: Some(Box::new(move || Some(scheme.get()))),
        render_hold: Some(Box::new(move |hold| capture.on_hold(&hold))),
        ..Effects::default()
    }
}
