use std::marker::PhantomData;
use std::mem::size_of;
use std::ptr;

use ghostty_vt_sys as ffi;

use crate::effects::{EffectState, Effects};
use crate::grid_ref::read_grid_ref_cell;
use crate::types::{Error, PointCoord, PointTag, Rgb, Screen, result, string};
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

fn get_rgb(t: &Terminal, data: ffi::GhosttyTerminalData) -> Result<Option<Rgb>, Error> {
    let mut raw = ffi::GhosttyColorRgb { r: 0, g: 0, b: 0 };
    // SAFETY: `out` points to a GhosttyColorRgb, the documented output type.
    match result(unsafe {
        ffi::ghostty_terminal_get(
            t.handle,
            data,
            (&mut raw as *mut ffi::GhosttyColorRgb).cast(),
        )
    }) {
        Ok(()) => Ok(Some(raw.into())),
        Err(Error::NoValue) => Ok(None),
        Err(err) => Err(err),
    }
}

fn get_palette(t: &Terminal, data: ffi::GhosttyTerminalData) -> Result<[Rgb; 256], Error> {
    let mut raw = [ffi::GhosttyColorRgb { r: 0, g: 0, b: 0 }; 256];
    // SAFETY: `out` points to 256 GhosttyColorRgb values, the documented output type.
    result(unsafe { ffi::ghostty_terminal_get(t.handle, data, raw.as_mut_ptr().cast()) })?;
    Ok(raw.map(Rgb::from))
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
        let sets: [(ffi::GhosttyTerminalOption, Trampoline); 9] = [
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
            (
                ffi::GHOSTTY_TERMINAL_OPT_RENDER_HOLD,
                hook_ptr!(
                    crate::effects::on_render_hold,
                    unsafe extern "C" fn(ffi::GhosttyTerminal, *mut std::ffi::c_void, bool)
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
            e.render_hold.is_some(),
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

    pub fn vt_write_until_osc_end(&mut self, data: &[u8]) -> Result<(usize, bool), Error> {
        if data.is_empty() {
            return Ok((0, false));
        }
        // SAFETY: zeroed C struct with `size` initialized per ghostty_terminal_vt_write_until.
        let mut stop: ffi::GhosttyTerminalWriteStop = unsafe { std::mem::zeroed() };
        stop.size = size_of::<ffi::GhosttyTerminalWriteStop>();
        let boundaries = ffi::GHOSTTY_TERMINAL_BOUNDARY_OSC_END;
        // SAFETY: `data` is a valid slice and `stop` is a properly sized out struct.
        match unsafe {
            ffi::ghostty_terminal_vt_write_until(
                self.handle,
                data.as_ptr(),
                data.len(),
                boundaries,
                &mut stop,
            )
        } {
            ffi::GHOSTTY_SUCCESS => Ok((stop.consumed, stop.reached != 0)),
            ffi::GHOSTTY_NO_VALUE => Ok((stop.consumed, false)),
            code => Err(crate::types::error(code)),
        }
    }

    pub fn set_default_cursor_blink(&mut self, blink: bool) -> Result<(), Error> {
        // SAFETY: the value is a bool, as this option documents in terminal.h.
        result(unsafe {
            ffi::ghostty_terminal_set(
                self.handle,
                ffi::GHOSTTY_TERMINAL_OPT_DEFAULT_CURSOR_BLINK,
                (&raw const blink).cast(),
            )
        })
    }

    pub fn set_default_colors(
        &mut self,
        fg: crate::types::Rgb,
        bg: crate::types::Rgb,
        cursor: crate::types::Rgb,
        ansi_16: &[crate::types::Rgb; 16],
    ) -> Result<(), Error> {
        let fg_raw = ffi::GhosttyColorRgb {
            r: fg.r,
            g: fg.g,
            b: fg.b,
        };
        let bg_raw = ffi::GhosttyColorRgb {
            r: bg.r,
            g: bg.g,
            b: bg.b,
        };
        let cur_raw = ffi::GhosttyColorRgb {
            r: cursor.r,
            g: cursor.g,
            b: cursor.b,
        };
        let mut palette = [ffi::GhosttyColorRgb { r: 0, g: 0, b: 0 }; 256];
        // SAFETY: `palette` is a 256-entry GhosttyColorRgb array as required by DATA_COLOR_PALETTE_DEFAULT.
        result(unsafe {
            ffi::ghostty_terminal_get(
                self.handle,
                ffi::GHOSTTY_TERMINAL_DATA_COLOR_PALETTE_DEFAULT,
                palette.as_mut_ptr().cast(),
            )
        })?;
        for (dst, src) in palette.iter_mut().zip(ansi_16.iter()) {
            *dst = ffi::GhosttyColorRgb {
                r: src.r,
                g: src.g,
                b: src.b,
            };
        }
        // SAFETY: each value pointer matches the documented input type in terminal.h.
        result(unsafe {
            ffi::ghostty_terminal_set(
                self.handle,
                ffi::GHOSTTY_TERMINAL_OPT_COLOR_FOREGROUND,
                (&fg_raw as *const ffi::GhosttyColorRgb).cast(),
            )
        })?;
        // SAFETY: same as above.
        result(unsafe {
            ffi::ghostty_terminal_set(
                self.handle,
                ffi::GHOSTTY_TERMINAL_OPT_COLOR_BACKGROUND,
                (&bg_raw as *const ffi::GhosttyColorRgb).cast(),
            )
        })?;
        // SAFETY: same as above.
        result(unsafe {
            ffi::ghostty_terminal_set(
                self.handle,
                ffi::GHOSTTY_TERMINAL_OPT_COLOR_CURSOR,
                (&cur_raw as *const ffi::GhosttyColorRgb).cast(),
            )
        })?;
        // SAFETY: `palette` points to 256 GhosttyColorRgb values as documented.
        result(unsafe {
            ffi::ghostty_terminal_set(
                self.handle,
                ffi::GHOSTTY_TERMINAL_OPT_COLOR_PALETTE,
                palette.as_ptr().cast(),
            )
        })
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

    /// Bytes of memory that the screens, their history and their pictures hold.
    pub fn memory_bytes(&self) -> Result<u64, Error> {
        let mut usage = ffi::GhosttyTerminalMemoryUsage {
            size: size_of::<ffi::GhosttyTerminalMemoryUsage>(),
            ..Default::default()
        };
        // SAFETY: `out` points to a sized MemoryUsage, the documented output type.
        result(unsafe {
            ffi::ghostty_terminal_get(
                self.handle,
                ffi::GHOSTTY_TERMINAL_DATA_MEMORY_USAGE,
                (&mut usage as *mut ffi::GhosttyTerminalMemoryUsage).cast(),
            )
        })?;
        Ok(usage.primary_resident_bytes
            + usage.primary_image_bytes
            + usage.alternate_resident_bytes
            + usage.alternate_image_bytes)
    }

    /// Compresses a bounded part of the history, and returns true while more is left. Text that
    /// is read again is restored by the engine.
    pub fn compress_step(&mut self) -> Result<bool, Error> {
        let mut left: ffi::GhosttyTerminalCompressionResult = 0;
        // SAFETY: the handle is live and `out_result` is a valid slot.
        result(unsafe {
            ffi::ghostty_terminal_compress(
                self.handle,
                ffi::GHOSTTY_TERMINAL_COMPRESSION_MODE_INCREMENTAL,
                &mut left,
            )
        })?;
        Ok(left == ffi::GHOSTTY_TERMINAL_COMPRESSION_RESULT_PENDING)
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

    pub fn kitty_keyboard_flags(&self) -> Result<u8, Error> {
        let mut flags: u8 = 0;
        // SAFETY: `out` points to a u8, the documented output type.
        result(unsafe {
            ffi::ghostty_terminal_get(
                self.handle,
                ffi::GHOSTTY_TERMINAL_DATA_KITTY_KEYBOARD_FLAGS,
                (&mut flags as *mut u8).cast(),
            )
        })?;
        Ok(flags)
    }

    pub fn modify_other_keys(&self) -> Result<bool, Error> {
        get_bool(self, ffi::GHOSTTY_TERMINAL_DATA_MODIFY_OTHER_KEYS_STATE_2)
    }

    pub fn color_overrides(&self) -> Result<ColorOverrides, Error> {
        let changed = |now, default| {
            let now = get_rgb(self, now)?;
            Ok(now.filter(|_| Ok(now) != get_rgb(self, default)))
        };
        let now = get_palette(self, ffi::GHOSTTY_TERMINAL_DATA_COLOR_PALETTE)?;
        let default = get_palette(self, ffi::GHOSTTY_TERMINAL_DATA_COLOR_PALETTE_DEFAULT)?;
        Ok(ColorOverrides {
            foreground: changed(
                ffi::GHOSTTY_TERMINAL_DATA_COLOR_FOREGROUND,
                ffi::GHOSTTY_TERMINAL_DATA_COLOR_FOREGROUND_DEFAULT,
            )?,
            background: changed(
                ffi::GHOSTTY_TERMINAL_DATA_COLOR_BACKGROUND,
                ffi::GHOSTTY_TERMINAL_DATA_COLOR_BACKGROUND_DEFAULT,
            )?,
            cursor: changed(
                ffi::GHOSTTY_TERMINAL_DATA_COLOR_CURSOR,
                ffi::GHOSTTY_TERMINAL_DATA_COLOR_CURSOR_DEFAULT,
            )?,
            palette: (0..=u8::MAX)
                .zip(now.into_iter().zip(default))
                .filter(|(_, (now, default))| now != default)
                .map(|(index, (now, _))| (index, now))
                .collect(),
        })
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

    pub fn cell_graphemes_at(&self, tag: PointTag, coord: PointCoord) -> Result<String, Error> {
        let g = self.grid_ref(tag, coord)?;
        let mut stack = [0u32; 8];
        let mut written: usize = 0;
        // SAFETY: `g` is a valid snapshot ref and `stack` has 8 u32 slots.
        let code = unsafe {
            ffi::ghostty_grid_ref_graphemes(&g, stack.as_mut_ptr(), stack.len(), &mut written)
        };
        let codepoints: Vec<u32> = if code == ffi::GHOSTTY_SUCCESS {
            stack.get(..written).unwrap_or(&[]).to_vec()
        } else if code == ffi::GHOSTTY_OUT_OF_SPACE {
            let mut heap = vec![0u32; written];
            let mut written2: usize = 0;
            // SAFETY: `heap` has `written` u32 slots.
            result(unsafe {
                ffi::ghostty_grid_ref_graphemes(&g, heap.as_mut_ptr(), heap.len(), &mut written2)
            })?;
            heap.truncate(written2);
            heap
        } else {
            return Err(crate::types::error(code));
        };
        let mut text = String::with_capacity(codepoints.len());
        for cp in codepoints {
            if let Some(ch) = char::from_u32(cp) {
                text.push(ch);
            }
        }
        Ok(text)
    }

    pub fn row_wrapped_continuation(&self, tag: PointTag, y: u32) -> Result<bool, Error> {
        self.row_bool(tag, y, ffi::GHOSTTY_ROW_DATA_WRAP_CONTINUATION)
    }

    pub fn row_wrapped(&self, tag: PointTag, y: u32) -> Result<bool, Error> {
        self.row_bool(tag, y, ffi::GHOSTTY_ROW_DATA_WRAP)
    }

    pub fn row_may_have_hyperlinks(&self, tag: PointTag, y: u32) -> Result<bool, Error> {
        self.row_bool(tag, y, ffi::GHOSTTY_ROW_DATA_HYPERLINK)
    }

    pub fn row_in_prompt(&self, tag: PointTag, y: u32) -> Result<bool, Error> {
        let row = self.row(tag, y)?;
        let mut value = ffi::GHOSTTY_ROW_SEMANTIC_NONE;
        // SAFETY: `value` is a GhosttyRowSemanticPrompt, the output type of this key.
        result(unsafe {
            ffi::ghostty_row_get(
                row,
                ffi::GHOSTTY_ROW_DATA_SEMANTIC_PROMPT,
                (&raw mut value).cast(),
            )
        })?;
        Ok(value != ffi::GHOSTTY_ROW_SEMANTIC_NONE)
    }

    fn row(&self, tag: PointTag, y: u32) -> Result<ffi::GhosttyRow, Error> {
        let g = self.grid_ref(tag, PointCoord { x: 0, y })?;
        let mut row: ffi::GhosttyRow = 0;
        // SAFETY: `g` is a valid snapshot ref and `row` is a valid output slot.
        result(unsafe { ffi::ghostty_grid_ref_row(&g, &mut row) })?;
        Ok(row)
    }

    fn row_bool(&self, tag: PointTag, y: u32, data: ffi::GhosttyRowData) -> Result<bool, Error> {
        let row = self.row(tag, y)?;
        let mut value = false;
        // SAFETY: `value` is a bool, the output type of every key passed here.
        result(unsafe { ffi::ghostty_row_get(row, data, (&mut value as *mut bool).cast()) })?;
        Ok(value)
    }

    pub fn hyperlink_at(&self, tag: PointTag, coord: PointCoord) -> Result<Option<String>, Error> {
        let g = self.grid_ref(tag, coord)?;
        let mut needed: usize = 0;
        // SAFETY: NULL buffer with len 0 queries the URI byte length.
        let code =
            unsafe { ffi::ghostty_grid_ref_hyperlink_uri(&g, ptr::null_mut(), 0, &mut needed) };
        if code == ffi::GHOSTTY_SUCCESS && needed == 0 {
            return Ok(None);
        }
        if code != ffi::GHOSTTY_OUT_OF_SPACE {
            return Err(crate::types::error(code));
        }
        let mut buf = vec![0u8; needed];
        let mut written: usize = 0;
        // SAFETY: `buf` is an owned buffer of `needed` bytes.
        result(unsafe {
            ffi::ghostty_grid_ref_hyperlink_uri(&g, buf.as_mut_ptr(), buf.len(), &mut written)
        })?;
        buf.truncate(written);
        Ok(Some(String::from_utf8_lossy(&buf).into_owned()))
    }

    pub fn select_range(
        &self,
        start_tag: PointTag,
        start: PointCoord,
        end_tag: PointTag,
        end: PointCoord,
        rectangle: bool,
    ) -> Result<Selection, Error> {
        let start_ref = self.grid_ref(start_tag, start)?;
        let end_ref = self.grid_ref(end_tag, end)?;
        Ok(Selection {
            raw: ffi::GhosttySelection {
                start: start_ref,
                end: end_ref,
                rectangle,
            },
        })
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
        self.select_word_at(PointTag::Active, coord)
    }

    pub fn select_word_at(
        &self,
        tag: PointTag,
        coord: PointCoord,
    ) -> Result<Option<Selection>, Error> {
        let options = ffi::GhosttyTerminalSelectWordOptions {
            size: size_of::<ffi::GhosttyTerminalSelectWordOptions>(),
            ref_: self.grid_ref(tag, coord)?,
            boundary_codepoints: ptr::null(),
            boundary_codepoints_len: 0,
        };
        self.select_derive(|handle, out| {
            // SAFETY: both pointers are valid for the call.
            unsafe { ffi::ghostty_terminal_select_word(handle, &options, out) }
        })
    }

    pub fn select_line_at(
        &self,
        tag: PointTag,
        coord: PointCoord,
    ) -> Result<Option<Selection>, Error> {
        let options = ffi::GhosttyTerminalSelectLineOptions {
            size: size_of::<ffi::GhosttyTerminalSelectLineOptions>(),
            ref_: self.grid_ref(tag, coord)?,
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

    pub fn is_selected(&self, tag: PointTag, coord: PointCoord) -> Result<bool, Error> {
        let Some(selection) = self.selection()? else {
            return Ok(false);
        };
        let mut contains = false;
        // SAFETY: the selection was read from this terminal just above, so its
        // references are live, and `contains` is a valid output slot.
        result(unsafe {
            ffi::ghostty_terminal_selection_contains(
                self.handle,
                &selection.raw,
                point(tag.raw(), coord),
                &mut contains,
            )
        })?;
        Ok(contains)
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

#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct ColorOverrides {
    pub foreground: Option<Rgb>,
    pub background: Option<Rgb>,
    pub cursor: Option<Rgb>,
    pub palette: Vec<(u8, Rgb)>,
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
