use ghostty_vt_sys as ffi;

use crate::render::LiveTerminal;
use crate::types::string;

pub type WritePtyHook = Box<dyn FnMut(&[u8]) + 'static>;
pub type TitleChangedHook = Box<dyn FnMut(&str) + 'static>;
pub type PwdChangedHook = Box<dyn FnMut(&str) + 'static>;
pub type SemanticPromptHook = Box<dyn FnMut(SemanticPromptEvent) + 'static>;
pub type ProgramStatusHook = Box<dyn FnMut(ProgramStatus) + 'static>;
pub type UnknownSequenceHook = Box<dyn FnMut(UnknownSequence) + 'static>;
pub type ClipboardWriteHook =
    Box<dyn FnMut(&ClipboardWrite<'_>) -> (ClipboardWriteResult, bool) + 'static>;
pub type ClipboardReadHook =
    Box<dyn FnMut(&ClipboardRead<'_>) -> Option<Vec<(String, Vec<u8>)>> + 'static>;
pub type RenderHoldHook = Box<dyn FnMut(RenderHold<'_>) + 'static>;
pub type ColorSchemeHook = Box<dyn FnMut() -> Option<ColorScheme> + 'static>;

#[derive(Default)]
pub struct Effects {
    pub write_pty: Option<WritePtyHook>,
    pub title_changed: Option<TitleChangedHook>,
    pub pwd_changed: Option<PwdChangedHook>,
    pub semantic_prompt: Option<SemanticPromptHook>,
    pub program_status: Option<ProgramStatusHook>,
    pub unknown_sequence: Option<UnknownSequenceHook>,
    pub clipboard_write: Option<ClipboardWriteHook>,
    pub clipboard_read: Option<ClipboardReadHook>,
    pub color_scheme: Option<ColorSchemeHook>,
    pub render_hold: Option<RenderHoldHook>,
}

pub enum RenderHold<'a> {
    Began(LiveTerminal<'a>),
    Ended,
}

pub(crate) struct EffectState {
    pub effects: Effects,
    pub unknown_max_bytes: usize,
}

#[derive(Clone, Debug)]
pub struct SemanticPromptEvent {
    pub kind: SemanticPromptKind,
    pub prompt_kind: PromptKind,
    pub exit_code: Option<i32>,
    pub command: String,
    pub error: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SemanticPromptKind {
    PromptStart,
    InputStart,
    OutputStart,
    CommandEnd,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PromptKind {
    Primary,
    Right,
    Continuation,
    Secondary,
}

#[derive(Clone, Debug)]
pub struct ProgramStatus {
    pub state: ProgramStatusState,
    pub kind: ProgramStatusKind,
    pub progress: Option<u8>,
    pub id: String,
    pub app: String,
    pub title: String,
    pub message: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ProgramStatusState {
    Idle,
    Working,
    Done,
    Blocked,
    Error,
    Clear,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ProgramStatusKind {
    None,
    Permission,
    Question,
    Auth,
}

#[derive(Clone, Debug)]
pub struct UnknownSequence {
    pub content: Vec<u8>,
    pub terminator: Terminator,
    pub truncated: bool,
    pub kind: UnknownKind,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UnknownKind {
    Apc,
    Osc,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Terminator {
    St,
    Bel,
}

impl Terminator {
    fn from_raw(raw: ffi::GhosttyOscTerminator) -> Self {
        match raw {
            ffi::GHOSTTY_OSC_TERMINATOR_BEL => Self::Bel,
            _ => Self::St,
        }
    }
}

pub struct ClipboardWrite<'a> {
    pub(crate) raw: &'a ffi::GhosttyClipboardWrite,
}

impl ClipboardWrite<'_> {
    pub fn location(&self) -> ClipboardLocation {
        match self.raw.location {
            ffi::GHOSTTY_CLIPBOARD_LOCATION_SELECTION => ClipboardLocation::Selection,
            ffi::GHOSTTY_CLIPBOARD_LOCATION_PRIMARY => ClipboardLocation::Primary,
            ffi::GHOSTTY_CLIPBOARD_LOCATION_STANDARD => ClipboardLocation::Standard,
            _ => ClipboardLocation::Unnamed,
        }
    }

    pub fn contents(&self) -> Vec<(String, Vec<u8>)> {
        contents_of(self.raw.contents, self.raw.contents_len)
    }

    pub fn name(&self) -> String {
        // SAFETY: the string is borrowed and valid for the callback.
        unsafe { string(self.raw.name) }
    }

    pub fn granted(&self) -> bool {
        self.raw.granted
    }

    pub fn can_remember(&self) -> bool {
        self.raw.can_remember
    }
}

pub(crate) fn contents_of(
    ptr: *const ffi::GhosttyClipboardContent,
    len: usize,
) -> Vec<(String, Vec<u8>)> {
    if ptr.is_null() || len == 0 {
        return Vec::new();
    }
    // SAFETY: `ptr` points to `len` valid entries for the callback's
    // duration, per the clipboard contract in terminal.h.
    let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
    slice
        .iter()
        .map(|c| {
            (
                // SAFETY: borrowed strings, valid for the callback.
                unsafe { string(c.mime) },
                // SAFETY: borrowed strings, valid for the callback.
                unsafe { string(c.data) }.into_bytes(),
            )
        })
        .collect()
}

pub struct ClipboardRead<'a> {
    pub(crate) raw: &'a ffi::GhosttyClipboardRead,
}

impl ClipboardRead<'_> {
    pub fn location(&self) -> ClipboardLocation {
        match self.raw.location {
            ffi::GHOSTTY_CLIPBOARD_LOCATION_SELECTION => ClipboardLocation::Selection,
            ffi::GHOSTTY_CLIPBOARD_LOCATION_PRIMARY => ClipboardLocation::Primary,
            ffi::GHOSTTY_CLIPBOARD_LOCATION_STANDARD => ClipboardLocation::Standard,
            _ => ClipboardLocation::Unnamed,
        }
    }

    pub fn mimes(&self) -> Vec<String> {
        if self.raw.mimes.is_null() || self.raw.mimes_len == 0 {
            return Vec::new();
        }
        // SAFETY: `mimes` points to `mimes_len` valid strings for the
        // callback's duration.
        let slice = unsafe { std::slice::from_raw_parts(self.raw.mimes, self.raw.mimes_len) };
        slice
            .iter()
            // SAFETY: borrowed string, valid for the callback.
            .map(|s| unsafe { string(*s) })
            .collect()
    }

    pub fn granted(&self) -> bool {
        self.raw.granted
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ClipboardLocation {
    Standard,
    Selection,
    Primary,
    Unnamed,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ClipboardWriteResult {
    Success,
    Denied,
    Unsupported,
    Busy,
    InvalidData,
    IoError,
}

impl ClipboardWriteResult {
    pub(crate) const fn raw(self) -> ffi::GhosttyClipboardWriteResult {
        match self {
            Self::Success => ffi::GHOSTTY_CLIPBOARD_WRITE_RESULT_SUCCESS,
            Self::Denied => ffi::GHOSTTY_CLIPBOARD_WRITE_RESULT_DENIED,
            Self::Unsupported => ffi::GHOSTTY_CLIPBOARD_WRITE_RESULT_UNSUPPORTED,
            Self::Busy => ffi::GHOSTTY_CLIPBOARD_WRITE_RESULT_BUSY,
            Self::InvalidData => ffi::GHOSTTY_CLIPBOARD_WRITE_RESULT_INVALID_DATA,
            Self::IoError => ffi::GHOSTTY_CLIPBOARD_WRITE_RESULT_IO_ERROR,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ColorScheme {
    Light,
    Dark,
}

fn dispatch<T>(
    userdata: *mut std::ffi::c_void,
    f: impl FnOnce(&mut EffectState) -> T,
) -> Option<T> {
    if userdata.is_null() {
        return None;
    }
    // SAFETY: `userdata` is the EffectState the owning Terminal allocated.
    // Callbacks run synchronously inside Terminal methods that hold the only
    // usable reference, so no aliasing exists during the call.
    let state = unsafe { &mut *(userdata as *mut EffectState) };
    Some(f(state))
}

fn read_borrowed_string(terminal: ffi::GhosttyTerminal, data: ffi::GhosttyTerminalData) -> String {
    let mut raw = ffi::GhosttyString {
        ptr: std::ptr::null(),
        len: 0,
    };
    // SAFETY: `terminal` is the live handle the callback receives, and
    // DATA_TITLE/DATA_PWD write one GhosttyString.
    unsafe {
        ffi::ghostty_terminal_get(terminal, data, (&mut raw as *mut ffi::GhosttyString).cast())
    };
    // SAFETY: the string is borrowed from the terminal and valid now.
    unsafe { string(raw) }
}

pub(crate) unsafe extern "C" fn on_write_pty(
    _terminal: ffi::GhosttyTerminal,
    userdata: *mut std::ffi::c_void,
    data: *const u8,
    len: usize,
) {
    dispatch(userdata, |e| {
        if let Some(hook) = e.effects.write_pty.as_mut() {
            // SAFETY: the library passes a borrowed buffer of `len` bytes.
            let bytes = unsafe { std::slice::from_raw_parts(data, len) };
            hook(bytes);
        }
    });
}

pub(crate) unsafe extern "C" fn on_title_changed(
    terminal: ffi::GhosttyTerminal,
    userdata: *mut std::ffi::c_void,
) {
    dispatch(userdata, |e| {
        if let Some(hook) = e.effects.title_changed.as_mut() {
            hook(&read_borrowed_string(
                terminal,
                ffi::GHOSTTY_TERMINAL_DATA_TITLE,
            ));
        }
    });
}

pub(crate) unsafe extern "C" fn on_pwd_changed(
    terminal: ffi::GhosttyTerminal,
    userdata: *mut std::ffi::c_void,
) {
    dispatch(userdata, |e| {
        if let Some(hook) = e.effects.pwd_changed.as_mut() {
            hook(&read_borrowed_string(
                terminal,
                ffi::GHOSTTY_TERMINAL_DATA_PWD,
            ));
        }
    });
}

pub(crate) unsafe extern "C" fn on_semantic_prompt(
    _terminal: ffi::GhosttyTerminal,
    userdata: *mut std::ffi::c_void,
    event: *const ffi::GhosttyTerminalSemanticPrompt,
) {
    dispatch(userdata, |e| {
        if let Some(hook) = e.effects.semantic_prompt.as_mut() {
            // SAFETY: the library passes a valid borrowed event.
            let ev = unsafe { &*event };
            hook(SemanticPromptEvent {
                kind: match ev.kind {
                    ffi::GHOSTTY_SEMANTIC_PROMPT_INPUT_START => SemanticPromptKind::InputStart,
                    ffi::GHOSTTY_SEMANTIC_PROMPT_OUTPUT_START => SemanticPromptKind::OutputStart,
                    ffi::GHOSTTY_SEMANTIC_PROMPT_COMMAND_END => SemanticPromptKind::CommandEnd,
                    _ => SemanticPromptKind::PromptStart,
                },
                prompt_kind: match ev.prompt_kind {
                    ffi::GHOSTTY_SEMANTIC_PROMPT_PROMPT_RIGHT => PromptKind::Right,
                    ffi::GHOSTTY_SEMANTIC_PROMPT_PROMPT_CONTINUATION => PromptKind::Continuation,
                    ffi::GHOSTTY_SEMANTIC_PROMPT_PROMPT_SECONDARY => PromptKind::Secondary,
                    _ => PromptKind::Primary,
                },
                exit_code: ev.has_exit_code.then_some(ev.exit_code),
                // SAFETY: borrowed strings, valid for the callback.
                command: unsafe { string(ev.command) },
                // SAFETY: borrowed strings, valid for the callback.
                error: unsafe { string(ev.error) },
            });
        }
    });
}

pub(crate) unsafe extern "C" fn on_render_hold(
    terminal: ffi::GhosttyTerminal,
    userdata: *mut std::ffi::c_void,
    began: bool,
) {
    dispatch(userdata, |e| {
        if let Some(hook) = e.effects.render_hold.as_mut() {
            hook(if began {
                RenderHold::Began(LiveTerminal::new(terminal))
            } else {
                RenderHold::Ended
            });
        }
    });
}

pub(crate) unsafe extern "C" fn on_program_status(
    _terminal: ffi::GhosttyTerminal,
    userdata: *mut std::ffi::c_void,
    report: *const ffi::GhosttyTerminalProgramStatus,
) {
    dispatch(userdata, |e| {
        if let Some(hook) = e.effects.program_status.as_mut() {
            // SAFETY: the library passes a valid borrowed report.
            let r = unsafe { &*report };
            hook(ProgramStatus {
                state: match r.state {
                    ffi::GHOSTTY_PROGRAM_STATUS_STATE_WORKING => ProgramStatusState::Working,
                    ffi::GHOSTTY_PROGRAM_STATUS_STATE_DONE => ProgramStatusState::Done,
                    ffi::GHOSTTY_PROGRAM_STATUS_STATE_BLOCKED => ProgramStatusState::Blocked,
                    ffi::GHOSTTY_PROGRAM_STATUS_STATE_ERROR => ProgramStatusState::Error,
                    ffi::GHOSTTY_PROGRAM_STATUS_STATE_CLEAR => ProgramStatusState::Clear,
                    _ => ProgramStatusState::Idle,
                },
                kind: match r.kind {
                    ffi::GHOSTTY_PROGRAM_STATUS_KIND_PERMISSION => ProgramStatusKind::Permission,
                    ffi::GHOSTTY_PROGRAM_STATUS_KIND_QUESTION => ProgramStatusKind::Question,
                    ffi::GHOSTTY_PROGRAM_STATUS_KIND_AUTH => ProgramStatusKind::Auth,
                    _ => ProgramStatusKind::None,
                },
                progress: (r.progress >= 0).then(|| u8::try_from(r.progress).unwrap_or(u8::MAX)),
                // SAFETY: borrowed strings, valid for the callback.
                id: unsafe { string(r.id) },
                // SAFETY: borrowed strings, valid for the callback.
                app: unsafe { string(r.app) },
                // SAFETY: borrowed strings, valid for the callback.
                title: unsafe { string(r.title) },
                // SAFETY: borrowed strings, valid for the callback.
                message: unsafe { string(r.message) },
            });
        }
    });
}

pub(crate) unsafe extern "C" fn on_unknown_sequence(
    _terminal: ffi::GhosttyTerminal,
    userdata: *mut std::ffi::c_void,
    sequence: *const ffi::GhosttyTerminalUnknownSequence,
) {
    dispatch(userdata, |e| {
        if let Some(hook) = e.effects.unknown_sequence.as_mut() {
            // SAFETY: the library passes a valid borrowed sequence.
            let seq = unsafe { &*sequence };
            let is_osc = seq.tag == ffi::GHOSTTY_TERMINAL_UNKNOWN_SEQUENCE_OSC;
            let (content, truncated, terminator) = if is_osc {
                // SAFETY: the tag selects this union arm.
                let osc = unsafe { &seq.value.osc };
                (
                    // SAFETY: borrowed string, valid for the callback.
                    unsafe { string(osc.content) }.into_bytes(),
                    osc.truncated,
                    osc.terminator,
                )
            } else {
                // SAFETY: the tag selects this union arm.
                let apc = unsafe { &seq.value.apc };
                (
                    // SAFETY: borrowed string, valid for the callback.
                    unsafe { string(apc.content) }.into_bytes(),
                    apc.truncated,
                    ffi::GHOSTTY_OSC_TERMINATOR_ST,
                )
            };
            hook(UnknownSequence {
                kind: if is_osc {
                    UnknownKind::Osc
                } else {
                    UnknownKind::Apc
                },
                content,
                truncated,
                terminator: Terminator::from_raw(terminator),
            });
        }
    });
}

pub(crate) unsafe extern "C" fn on_clipboard_write(
    _terminal: ffi::GhosttyTerminal,
    userdata: *mut std::ffi::c_void,
    write: *const ffi::GhosttyClipboardWrite,
) {
    dispatch(userdata, |e| {
        if let Some(hook) = e.effects.clipboard_write.as_mut() {
            // SAFETY: the library passes a valid borrowed request.
            let request = ClipboardWrite {
                raw: unsafe { &*write },
            };
            let (result, remember) = hook(&request);
            let reply = ffi::GhosttyClipboardWriteReply {
                size: size_of::<ffi::GhosttyClipboardWriteReply>(),
                result: result.raw(),
                remember,
            };
            // SAFETY: the request outlives the call and the reply is valid
            // for its duration, per the contract in terminal.h.
            unsafe { ((*write).reply)(write, &reply) };
        }
    });
}

pub(crate) unsafe extern "C" fn on_clipboard_read(
    _terminal: ffi::GhosttyTerminal,
    userdata: *mut std::ffi::c_void,
    read: *const ffi::GhosttyClipboardRead,
) {
    dispatch(userdata, |e| {
        if let Some(hook) = e.effects.clipboard_read.as_mut() {
            // SAFETY: the library passes a valid borrowed request.
            let request = ClipboardRead {
                raw: unsafe { &*read },
            };
            let served = hook(&request).filter(|v| !v.is_empty());
            let mut reply = ffi::GhosttyClipboardReadReply {
                size: size_of::<ffi::GhosttyClipboardReadReply>(),
                result: ffi::GHOSTTY_CLIPBOARD_READ_RESULT_DENIED,
                contents: std::ptr::null(),
                contents_len: 0,
                available: std::ptr::null(),
                available_len: 0,
                remember: false,
            };
            let mut items: Vec<ffi::GhosttyClipboardContent>;
            if let Some(entries) = served {
                items = entries
                    .into_iter()
                    .map(|(mime, data)| ffi::GhosttyClipboardContent {
                        mime: ffi::GhosttyString {
                            ptr: mime.as_bytes().as_ptr(),
                            len: mime.len(),
                        },
                        data: ffi::GhosttyString {
                            ptr: data.as_ptr(),
                            len: data.len(),
                        },
                    })
                    .collect();
                reply.result = ffi::GHOSTTY_CLIPBOARD_READ_RESULT_SUCCESS;
                reply.contents = items.as_mut_ptr();
                reply.contents_len = items.len();
            }
            // SAFETY: the reply and its borrowed arrays stay valid for the
            // reply call, per the contract in terminal.h.
            unsafe { ((*read).reply)(read, &reply) };
        }
    });
}

pub(crate) unsafe extern "C" fn on_color_scheme(
    _terminal: ffi::GhosttyTerminal,
    userdata: *mut std::ffi::c_void,
    out_scheme: *mut ffi::GhosttyColorScheme,
) -> bool {
    dispatch(userdata, |e| {
        if let Some(hook) = e.effects.color_scheme.as_mut() {
            match hook() {
                Some(ColorScheme::Dark) => {
                    // SAFETY: `out_scheme` is the library's output slot.
                    unsafe { *out_scheme = ffi::GHOSTTY_COLOR_SCHEME_DARK }
                }
                Some(ColorScheme::Light) => {
                    // SAFETY: `out_scheme` is the library's output slot.
                    unsafe { *out_scheme = ffi::GHOSTTY_COLOR_SCHEME_LIGHT }
                }
                None => return false,
            }
            true
        } else {
            false
        }
    })
    .unwrap_or(false)
}
