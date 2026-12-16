use std::marker::PhantomData;
use std::mem::size_of;
use std::ptr;

use ghostty_vt_sys as ffi;

use crate::effects::{EffectState, Effects};
use crate::grid_ref::read_grid_ref_cell;
use crate::types::{Error, PointCoord, PointTag, Screen, result, string};
use crate::{GridRefCell, KittyGraphicsRef, Mode, Paste, Selection, TrackedGridRef};

macro_rules! hook_ptr {
    ($f:expr, $sig:ty) => {
        ($f as $sig) as usize as *const std::ffi::c_void
    };
}

pub(crate) fn point(tag: ffi::GhosttyPointTag, coord: PointCoord) -> ffi::GhosttyPoint {
    ffi::GhosttyPoint {
        tag,
        value: ffi::GhosttyPointValue {
            coordinate: ffi::GhosttyPointCoordinate {
                x: coord.x,
                y: coord.y,
            },
        },
    }
}

fn get_u16(t: &Terminal, data: ffi::GhosttyTerminalData) -> Result<u16, Error> {
    let mut v: u16 = 0;
    // SAFETY: `out` points to a u16, the documented output type for this key.
    result(unsafe { ffi::ghostty_terminal_get(t.handle, data, (&mut v as *mut u16).cast()) })?;
    Ok(v)
}

fn get_bool(t: &Terminal, data: ffi::GhosttyTerminalData) -> Result<bool, Error> {
    let mut v: bool = false;
    // SAFETY: `out` points to a bool, the documented output type.
    result(unsafe { ffi::ghostty_terminal_get(t.handle, data, (&mut v as *mut bool).cast()) })?;
    Ok(v)
}

fn get_string(t: &Terminal, data: ffi::GhosttyTerminalData) -> Result<String, Error> {
    let mut raw = ffi::GhosttyString {
        ptr: ptr::null(),
        len: 0,
    };
    // SAFETY: `out` points to a GhosttyString, the documented output type.
    result(unsafe {
        ffi::ghostty_terminal_get(t.handle, data, (&mut raw as *mut ffi::GhosttyString).cast())
    })?;
    // SAFETY: the string is borrowed from the terminal, valid until the next
    // mutating call.
    Ok(unsafe { string(raw) })
}

pub struct Terminal {
    pub(crate) handle: ffi::GhosttyTerminal,

    effects: Box<EffectState>,
}

// SAFETY: the C terminal owns no Rust data that could dangle; `effects` moves
// with it. Every use must still be serialized by the caller.
unsafe impl Send for Terminal {}

impl Terminal {
    pub fn new(cols: u16, rows: u16, scrollback: Option<usize>) -> Result<Self, Error> {
        let mut effects = Box::new(EffectState {
            effects: Effects::default(),
            unknown_max_bytes: 0,
        });
        let userdata = effects.as_mut() as *mut EffectState as *mut std::ffi::c_void;

        let mut handle: ffi::GhosttyTerminal = ptr::null_mut();
        // SAFETY: `out` is a valid terminal handle slot; a NULL allocator
        // selects the library default.
        result(unsafe { ffi::ghostty_terminal_new(ptr::null(), &mut handle, cols, rows) })?;

        // SAFETY: `userdata` is the heap EffectState boxed above, which
        // outlives the terminal because this struct drops it second.
        unsafe {
            ffi::ghostty_terminal_set(
                handle,
                ffi::GHOSTTY_TERMINAL_OPT_USERDATA,
                userdata as *const std::ffi::c_void,
            )
        };

        let mut terminal = Self { handle, effects };
        if let Some(lines) = scrollback {
            terminal.set_scrollback_lines(lines)?;
        }
        Ok(terminal)
    }

    pub fn set_scrollback_lines(&mut self, lines: usize) -> Result<(), Error> {
        // SAFETY: the option reads one `size_t` value.
        result(unsafe {
            ffi::ghostty_terminal_set(
                self.handle,
                ffi::GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_LINES,
                (&lines as *const usize).cast(),
            )
        })
    }

    pub fn set_scrollback_bytes(&mut self, bytes: usize) -> Result<(), Error> {
        // SAFETY: the option reads one `size_t` value.
        result(unsafe {
            ffi::ghostty_terminal_set(
                self.handle,
                ffi::GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_BYTES,
                (&bytes as *const usize).cast(),
            )
        })
    }

    pub fn set_effects(&mut self, effects: Effects, unknown_max_bytes: usize) -> Result<(), Error> {
        self.effects.effects = effects;
        self.effects.unknown_max_bytes = unknown_max_bytes;
        let unknown: &usize = &self.effects.unknown_max_bytes;
        // SAFETY: the option reads one `size_t` value.
        result(unsafe {
            ffi::ghostty_terminal_set(
                self.handle,
                ffi::GHOSTTY_TERMINAL_OPT_UNKNOWN_MAX_BYTES,
                (unknown as *const usize).cast(),
            )
        })?;

        let e = &self.effects.effects;
        type Trampoline = *const std::ffi::c_void;
        let sets: [(ffi::GhosttyTerminalOption, Trampoline); 8] = [
            (
                ffi::GHOSTTY_TERMINAL_OPT_WRITE_PTY,
                hook_ptr!(
                    crate::effects::on_write_pty,
                    unsafe extern "C" fn(
                        ffi::GhosttyTerminal,
                        *mut std::ffi::c_void,
                        *const u8,
                        usize,
                    )
                ),
            ),
            (
                ffi::GHOSTTY_TERMINAL_OPT_TITLE_CHANGED,
                hook_ptr!(
                    crate::effects::on_title_changed,
                    unsafe extern "C" fn(ffi::GhosttyTerminal, *mut std::ffi::c_void)
                ),
            ),
            (
                ffi::GHOSTTY_TERMINAL_OPT_PWD_CHANGED,
                hook_ptr!(
                    crate::effects::on_pwd_changed,
                    unsafe extern "C" fn(ffi::GhosttyTerminal, *mut std::ffi::c_void)
                ),
            ),
            (
                ffi::GHOSTTY_TERMINAL_OPT_SEMANTIC_PROMPT,
                hook_ptr!(
                    crate::effects::on_semantic_prompt,
                    unsafe extern "C" fn(
                        ffi::GhosttyTerminal,
                        *mut std::ffi::c_void,
                        *const ffi::GhosttyTerminalSemanticPrompt,
                    )
                ),
            ),
            (
                ffi::GHOSTTY_TERMINAL_OPT_PROGRAM_STATUS,
                hook_ptr!(
                    crate::effects::on_program_status,
                    unsafe extern "C" fn(
                        ffi::GhosttyTerminal,
                        *mut std::ffi::c_void,
                        *const ffi::GhosttyTerminalProgramStatus,
                    )
                ),
            ),
            (
                ffi::GHOSTTY_TERMINAL_OPT_UNKNOWN_SEQUENCE,
                hook_ptr!(
                    crate::effects::on_unknown_sequence,
                    unsafe extern "C" fn(
                        ffi::GhosttyTerminal,
                        *mut std::ffi::c_void,
                        *const ffi::GhosttyTerminalUnknownSequence,
                    )
                ),
            ),
            (
                ffi::GHOSTTY_TERMINAL_OPT_CLIPBOARD_WRITE,
                hook_ptr!(
                    crate::effects::on_clipboard_write,
                    unsafe extern "C" fn(
                        ffi::GhosttyTerminal,
                        *mut std::ffi::c_void,
                        *const ffi::GhosttyClipboardWrite,
                    )
                ),
            ),
            (
                ffi::GHOSTTY_TERMINAL_OPT_CLIPBOARD_READ,
                hook_ptr!(
                    crate::effects::on_clipboard_read,
                    unsafe extern "C" fn(
                        ffi::GhosttyTerminal,
                        *mut std::ffi::c_void,
                        *const ffi::GhosttyClipboardRead,
                    )
                ),
            ),
        ];
        let present = [
            e.write_pty.is_some(),
            e.title_changed.is_some(),
            e.pwd_changed.is_some(),
            e.semantic_prompt.is_some(),
            e.program_status.is_some(),
            e.unknown_sequence.is_some(),
            e.clipboard_write.is_some(),
            e.clipboard_read.is_some(),
        ];
        for ((option, f), installed) in sets.into_iter().zip(present) {
            let value = if installed { f } else { ptr::null() };
            // SAFETY: each value is a callback function pointer, or NULL to
            // restore the option's default.
            result(unsafe { ffi::ghostty_terminal_set(self.handle, option, value) })?;
        }

        if e.color_scheme.is_some() {
            // SAFETY: the value is a callback function pointer.
            result(unsafe {
                ffi::ghostty_terminal_set(
                    self.handle,
                    ffi::GHOSTTY_TERMINAL_OPT_COLOR_SCHEME,
                    hook_ptr!(
                        crate::effects::on_color_scheme,
                        unsafe extern "C" fn(
                            ffi::GhosttyTerminal,
                            *mut std::ffi::c_void,
                            *mut ffi::GhosttyColorScheme,
                        ) -> bool
                    ),
                )
            })?;
        }
        Ok(())
    }

    pub fn vt_write(&mut self, data: &[u8]) {
        if data.is_empty() {
            return;
        }
        // SAFETY: `data` is a borrowed byte slice valid for the call.
        unsafe { ffi::ghostty_terminal_vt_write(self.handle, data.as_ptr(), data.len()) };
    }

    pub fn resize(
        &mut self,
        cols: u16,
        rows: u16,
        cell_width_px: u32,
        cell_height_px: u32,
    ) -> Result<(), Error> {
        // SAFETY: the handle is live and the arguments are plain integers.
        result(unsafe {
            ffi::ghostty_terminal_resize(self.handle, cols, rows, cell_width_px, cell_height_px)
        })
    }

    pub fn reset(&mut self) {
        // SAFETY: the handle is live; NULL is a documented no-op.
        unsafe { ffi::ghostty_terminal_reset(self.handle) };
    }

    pub fn cols(&self) -> Result<u16, Error> {
        get_u16(self, ffi::GHOSTTY_TERMINAL_DATA_COLS)
    }

    pub fn rows(&self) -> Result<u16, Error> {
        get_u16(self, ffi::GHOSTTY_TERMINAL_DATA_ROWS)
    }

    pub fn total_rows(&self) -> Result<usize, Error> {
        let mut v: usize = 0;
        // SAFETY: `out` points to a size_t, the documented output type.
        result(unsafe {
            ffi::ghostty_terminal_get(
                self.handle,
                ffi::GHOSTTY_TERMINAL_DATA_TOTAL_ROWS,
                (&mut v as *mut usize).cast(),
            )
        })?;
        Ok(v)
    }

    pub fn scrollback_rows(&self) -> Result<usize, Error> {
        let mut v: usize = 0;
        // SAFETY: `out` points to a size_t, the documented output type.
        result(unsafe {
            ffi::ghostty_terminal_get(
                self.handle,
                ffi::GHOSTTY_TERMINAL_DATA_SCROLLBACK_ROWS,
                (&mut v as *mut usize).cast(),
            )
        })?;
        Ok(v)
    }

    pub fn viewport_active(&self) -> Result<bool, Error> {
        get_bool(self, ffi::GHOSTTY_TERMINAL_DATA_VIEWPORT_ACTIVE)
    }

    pub fn active_screen(&self) -> Result<Screen, Error> {
        let mut v: ffi::GhosttyTerminalScreen = 0;
        // SAFETY: `out` points to the enum output type.
        result(unsafe {
            ffi::ghostty_terminal_get(
                self.handle,
                ffi::GHOSTTY_TERMINAL_DATA_ACTIVE_SCREEN,
                (&mut v as *mut ffi::GhosttyTerminalScreen).cast(),
            )
        })?;
        Ok(if v == ffi::GHOSTTY_TERMINAL_SCREEN_ALTERNATE {
            Screen::Alternate
        } else {
            Screen::Primary
        })
    }

    pub fn cursor(&self) -> Result<CursorPos, Error> {
        Ok(CursorPos {
            x: get_u16(self, ffi::GHOSTTY_TERMINAL_DATA_CURSOR_X)?,
            y: get_u16(self, ffi::GHOSTTY_TERMINAL_DATA_CURSOR_Y)?,
            pending_wrap: get_bool(self, ffi::GHOSTTY_TERMINAL_DATA_CURSOR_PENDING_WRAP)?,
            visible: get_bool(self, ffi::GHOSTTY_TERMINAL_DATA_CURSOR_VISIBLE)?,
            at_prompt: get_bool(self, ffi::GHOSTTY_TERMINAL_DATA_CURSOR_AT_PROMPT)?,
        })
    }

    pub fn title(&self) -> Result<String, Error> {
        get_string(self, ffi::GHOSTTY_TERMINAL_DATA_TITLE)
    }

    pub fn pwd(&self) -> Result<String, Error> {
        get_string(self, ffi::GHOSTTY_TERMINAL_DATA_PWD)
    }

    pub fn mouse_tracking(&self) -> Result<bool, Error> {
        get_bool(self, ffi::GHOSTTY_TERMINAL_DATA_MOUSE_TRACKING)
    }

    pub fn mode(&self, mode: Mode) -> Result<bool, Error> {
        let mut config = ffi::GhosttyTerminalModeConfig {
            mode: mode.packed(),
            value: false,
        };
        // SAFETY: `out` points to a ModeConfig with `mode` initialized, the
        // documented input/output type for DATA_MODE.
        result(unsafe {
            ffi::ghostty_terminal_get(
                self.handle,
                ffi::GHOSTTY_TERMINAL_DATA_MODE,
                (&mut config as *mut ffi::GhosttyTerminalModeConfig).cast(),
            )
        })?;
        Ok(config.value)
    }

    pub fn set_mode(&mut self, mode: Mode, value: bool) -> Result<(), Error> {
        let config = ffi::GhosttyTerminalModeConfig {
            mode: mode.packed(),
            value,
        };
        // SAFETY: the option reads one ModeConfig value.
        result(unsafe {
            ffi::ghostty_terminal_set(
                self.handle,
                ffi::GHOSTTY_TERMINAL_OPT_MODE,
                (&config as *const ffi::GhosttyTerminalModeConfig).cast(),
            )
        })
    }

    pub fn scrollbar(&self) -> Result<Scrollbar, Error> {
        let mut raw = ffi::GhosttyTerminalScrollbar::default();
        // SAFETY: `out` points to a Scrollbar, the documented output type.
        result(unsafe {
            ffi::ghostty_terminal_get(
                self.handle,
                ffi::GHOSTTY_TERMINAL_DATA_SCROLLBAR,
                (&mut raw as *mut ffi::GhosttyTerminalScrollbar).cast(),
            )
        })?;
        Ok(Scrollbar {
            total: raw.total,
            offset: raw.offset,
            len: raw.len,
        })
    }

    pub fn scroll_viewport(&mut self, behavior: ScrollViewport) -> Result<(), Error> {
        let raw = match behavior {
            ScrollViewport::Top => ffi::GhosttyTerminalScrollViewport {
                tag: ffi::GHOSTTY_TERMINAL_SCROLL_VIEWPORT_TOP,
                value: ffi::GhosttyTerminalScrollViewportValue { _padding: [0; 2] },
            },
            ScrollViewport::Bottom => ffi::GhosttyTerminalScrollViewport {
                tag: ffi::GHOSTTY_TERMINAL_SCROLL_VIEWPORT_BOTTOM,
                value: ffi::GhosttyTerminalScrollViewportValue { _padding: [0; 2] },
            },
            ScrollViewport::Delta(delta) => ffi::GhosttyTerminalScrollViewport {
                tag: ffi::GHOSTTY_TERMINAL_SCROLL_VIEWPORT_DELTA,
                value: ffi::GhosttyTerminalScrollViewportValue { delta },
            },
            ScrollViewport::Row(row) => ffi::GhosttyTerminalScrollViewport {
                tag: ffi::GHOSTTY_TERMINAL_SCROLL_VIEWPORT_ROW,
                value: ffi::GhosttyTerminalScrollViewportValue { row },
            },
            ScrollViewport::DeltaPrompt(delta) => ffi::GhosttyTerminalScrollViewport {
                tag: ffi::GHOSTTY_TERMINAL_SCROLL_VIEWPORT_DELTA_PROMPT,
                value: ffi::GhosttyTerminalScrollViewportValue {
                    delta_prompt: delta,
                },
            },
        };
        // SAFETY: the tagged union is fully initialized above.
        result(unsafe { ffi::ghostty_terminal_scroll_viewport(self.handle, raw) })
    }

    pub fn cell_at(&self, tag: PointTag, coord: PointCoord) -> Result<GridRefCell, Error> {
        Ok(read_grid_ref_cell(&self.grid_ref(tag, coord)?))
    }

    pub fn tracked_grid_ref(
        &self,
        tag: PointTag,
        coord: PointCoord,
    ) -> Result<TrackedGridRef, Error> {
        let mut raw: ffi::GhosttyTrackedGridRef = ptr::null_mut();
        // SAFETY: `out_ref` is a valid tracked reference slot.
        result(unsafe {
            ffi::ghostty_terminal_grid_ref_track(self.handle, point(tag.raw(), coord), &mut raw)
        })?;
        Ok(TrackedGridRef { raw })
    }

    pub(crate) fn tracked_grid_ref_set(
        &self,
        raw: ffi::GhosttyTrackedGridRef,
        tag: PointTag,
        coord: PointCoord,
    ) -> Result<(), Error> {
        // SAFETY: `raw` is a live tracked reference owned by the caller.
        result(unsafe {
            ffi::ghostty_tracked_grid_ref_set(raw, self.handle, point(tag.raw(), coord))
        })
    }

    pub fn select_word(&self, coord: PointCoord) -> Result<Option<Selection>, Error> {
        let options = ffi::GhosttyTerminalSelectWordOptions {
            size: size_of::<ffi::GhosttyTerminalSelectWordOptions>(),
            ref_: self.grid_ref(PointTag::Active, coord)?,
            boundary_codepoints: ptr::null(),
            boundary_codepoints_len: 0,
        };
        self.select_derive(|handle, out| {
            // SAFETY: both pointers are valid for the call.
            unsafe { ffi::ghostty_terminal_select_word(handle, &options, out) }
        })
    }

    pub fn select_line(&self, coord: PointCoord) -> Result<Option<Selection>, Error> {
        let options = ffi::GhosttyTerminalSelectLineOptions {
            size: size_of::<ffi::GhosttyTerminalSelectLineOptions>(),
            ref_: self.grid_ref(PointTag::Active, coord)?,
            whitespace: ptr::null(),
            whitespace_len: 0,
            semantic_prompt_boundary: false,
        };
        self.select_derive(|handle, out| {
            // SAFETY: both pointers are valid for the call.
            unsafe { ffi::ghostty_terminal_select_line(handle, &options, out) }
        })
    }

    pub fn select_all(&self) -> Result<Option<Selection>, Error> {
        self.select_derive(|handle, out| {
            // SAFETY: `out` is a valid selection slot.
            unsafe { ffi::ghostty_terminal_select_all(handle, out) }
        })
    }

    fn select_derive(
        &self,
        call: impl FnOnce(ffi::GhosttyTerminal, *mut ffi::GhosttySelection) -> ffi::GhosttyResult,
    ) -> Result<Option<Selection>, Error> {
        let mut raw = ffi::GhosttySelection {
            start: ffi::GhosttyGridRef {
                node: ptr::null_mut(),
                x: 0,
                y: 0,
            },
            end: ffi::GhosttyGridRef {
                node: ptr::null_mut(),
                x: 0,
                y: 0,
            },
            rectangle: false,
        };
        match call(self.handle, &mut raw) {
            ffi::GHOSTTY_SUCCESS => Ok(Some(Selection { raw })),
            ffi::GHOSTTY_NO_VALUE => Ok(None),
            code => Err(crate::types::error(code)),
        }
    }

    pub fn set_selection(&mut self, selection: Option<&Selection>) -> Result<(), Error> {
        let value = match selection {
            Some(s) => (&s.raw as *const ffi::GhosttySelection).cast(),
            None => ptr::null(),
        };
        // SAFETY: the selection is a valid snapshot for this terminal's
        // active screen, freshly derived above; NULL clears.
        result(unsafe {
            ffi::ghostty_terminal_set(self.handle, ffi::GHOSTTY_TERMINAL_OPT_SELECTION, value)
        })
    }

    pub fn selection(&self) -> Result<Option<Selection>, Error> {
        let mut raw = ffi::GhosttySelection {
            start: ffi::GhosttyGridRef {
                node: ptr::null_mut(),
                x: 0,
                y: 0,
            },
            end: ffi::GhosttyGridRef {
                node: ptr::null_mut(),
                x: 0,
                y: 0,
            },
            rectangle: false,
        };
        match unsafe {
            ffi::ghostty_terminal_get(
                self.handle,
                ffi::GHOSTTY_TERMINAL_DATA_SELECTION,
                (&mut raw as *mut ffi::GhosttySelection).cast(),
            )
        } {
            ffi::GHOSTTY_SUCCESS => Ok(Some(Selection { raw })),
            ffi::GHOSTTY_NO_VALUE => Ok(None),
            code => Err(crate::types::error(code)),
        }
    }

    pub fn kitty_graphics(&mut self) -> Result<Option<KittyGraphicsRef<'_>>, Error> {
        let mut raw: ffi::GhosttyKittyGraphics = ptr::null_mut();
        match unsafe {
            ffi::ghostty_terminal_get(
                self.handle,
                ffi::GHOSTTY_TERMINAL_DATA_KITTY_GRAPHICS,
                (&mut raw as *mut ffi::GhosttyKittyGraphics).cast(),
            )
        } {
            ffi::GHOSTTY_SUCCESS => Ok((!raw.is_null()).then_some(KittyGraphicsRef {
                raw,
                _t: PhantomData,
            })),
            ffi::GHOSTTY_NO_VALUE => Ok(None),
            code => Err(crate::types::error(code)),
        }
    }

    pub fn paste(&mut self, paste: &Paste) -> Result<bool, Error> {
        paste.run(self)
    }

    fn grid_ref(&self, tag: PointTag, coord: PointCoord) -> Result<ffi::GhosttyGridRef, Error> {
        let mut raw = ffi::GhosttyGridRef {
            node: ptr::null_mut(),
            x: 0,
            y: 0,
        };
        // SAFETY: `out_ref` is a valid grid reference slot.
        result(unsafe {
            ffi::ghostty_terminal_grid_ref(self.handle, point(tag.raw(), coord), &mut raw)
        })?;
        Ok(raw)
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        // SAFETY: the handle is live exactly once here.
        unsafe { ffi::ghostty_terminal_free(self.handle) };
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CursorPos {
    pub x: u16,
    pub y: u16,

    pub pending_wrap: bool,
    pub visible: bool,

    pub at_prompt: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScrollViewport {
    Top,
    Bottom,

    Delta(isize),

    Row(usize),

    DeltaPrompt(isize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Scrollbar {
    pub total: u64,
    pub offset: u64,
    pub len: u64,
}
