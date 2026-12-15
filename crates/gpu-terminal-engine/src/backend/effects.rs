//! Backend effects wiring: the `EffectsBuffer` bus that the `ghostty_vt` Effects callbacks
//! fill while the VT stream parses, built once per terminal and drained by `GhosttyBackend`,
//! plus the theme application the bus serves.

use std::sync::{Arc, Mutex};

use ghostty_vt::{
    ClipboardLocation, ClipboardWriteResult, ColorScheme, Effects, ProgramStatus, Rgb,
    SemanticPromptEvent, Terminal, UnknownSequence,
};
use gpu_terminal_host::contract::{Rgba, ThemePalette};

use crate::backend::events::ClipboardWriteEvent;

pub(super) type ClipboardReadProvider =
    Arc<dyn Fn(&[String]) -> Option<Vec<(String, Vec<u8>)>> + Send + Sync>;

pub(super) struct EffectsBuffer {
    pub(super) pty_replies: Vec<(Vec<u8>, bool)>,
    pub(super) titles: Vec<String>,
    pub(super) pwds: Vec<String>,
    pub(super) semantic_prompts: Vec<SemanticPromptEvent>,
    pub(super) program_statuses: Vec<ProgramStatus>,
    pub(super) unknown_sequences: Vec<UnknownSequence>,
    pub(super) clipboard_writes: Vec<ClipboardWriteEvent>,
    pub(super) clipboard_read_provider: Option<ClipboardReadProvider>,
    pub(super) color_scheme: ColorScheme,
    pub(super) in_paste: bool,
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

pub(super) fn build_effects(bus: Arc<Mutex<EffectsBuffer>>) -> Effects {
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

pub(super) fn color_scheme_for_bg(bg: Rgba) -> ColorScheme {
    let lum = 0.2126 * f32::from(bg.r) + 0.7152 * f32::from(bg.g) + 0.0722 * f32::from(bg.b);
    if lum > 128.0 {
        ColorScheme::Light
    } else {
        ColorScheme::Dark
    }
}

pub(super) fn apply_terminal_theme(terminal: &mut Terminal, theme: &ThemePalette) {
    let mut ansi = [Rgb::new(0, 0, 0); 16];
    for (dst, src) in ansi.iter_mut().zip(theme.ansi.iter()) {
        *dst = Rgb::new(src.r, src.g, src.b);
    }
    let _ = terminal.set_default_colors(
        Rgb::new(theme.fg.r, theme.fg.g, theme.fg.b),
        Rgb::new(theme.bg.r, theme.bg.g, theme.bg.b),
        Rgb::new(theme.cursor.r, theme.cursor.g, theme.cursor.b),
        &ansi,
    );
}
