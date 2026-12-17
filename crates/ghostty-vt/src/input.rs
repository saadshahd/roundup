use std::mem::size_of;
use std::ptr;

use ghostty_vt_sys as ffi;

use crate::terminal::Terminal;
use crate::types::{Error, result};

pub use ffi::GhosttyKey as Key;

pub type Mods = ffi::GhosttyMods;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum KeyAction {
    Release,
    Press,
    Repeat,
}

pub type KittyKeyFlags = ffi::GhosttyKittyKeyFlags;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OptionAsAlt {
    False,
    True,
    Left,
    Right,
}

pub struct KeyEvent {
    raw: ffi::GhosttyKeyEvent,
}

// SAFETY: the C event owns its own state; moving is safe.
unsafe impl Send for KeyEvent {}

impl Default for KeyEvent {
    fn default() -> Self {
        Self::new().unwrap_or(Self {
            raw: ptr::null_mut(),
        })
    }
}

impl KeyEvent {
    pub fn new() -> Result<Self, Error> {
        let mut raw: ffi::GhosttyKeyEvent = ptr::null_mut();
        // SAFETY: `event` is a valid key event slot.
        result(unsafe { ffi::ghostty_key_event_new(ptr::null(), &mut raw) })?;
        Ok(Self { raw })
    }

    pub fn action(&mut self, action: KeyAction) -> &mut Self {
        let raw = match action {
            KeyAction::Release => ffi::GHOSTTY_KEY_ACTION_RELEASE,
            KeyAction::Press => ffi::GHOSTTY_KEY_ACTION_PRESS,
            KeyAction::Repeat => ffi::GHOSTTY_KEY_ACTION_REPEAT,
        };
        // SAFETY: the handle is live and the action in range.
        result(unsafe { ffi::ghostty_key_event_set_action(self.raw, raw) }).ok();
        self
    }

    pub fn key(&mut self, key: Key) -> &mut Self {
        // SAFETY: the handle is live and the key in range.
        result(unsafe { ffi::ghostty_key_event_set_key(self.raw, key) }).ok();
        self
    }

    pub fn mods(&mut self, mods: Mods) -> &mut Self {
        // SAFETY: the handle is live.
        result(unsafe { ffi::ghostty_key_event_set_mods(self.raw, mods) }).ok();
        self
    }

    pub fn consumed_mods(&mut self, mods: Mods) -> &mut Self {
        // SAFETY: the handle is live.
        result(unsafe { ffi::ghostty_key_event_set_consumed_mods(self.raw, mods) }).ok();
        self
    }

    pub fn unshifted_codepoint(&mut self, codepoint: u32) -> &mut Self {
        // SAFETY: the handle is live.
        result(unsafe { ffi::ghostty_key_event_set_unshifted_codepoint(self.raw, codepoint) }).ok();
        self
    }

    pub fn text(&mut self, text: &str) -> &mut Self {
        let raw = ffi::GhosttyString {
            ptr: text.as_bytes().as_ptr(),
            len: text.len(),
        };
        // SAFETY: the event borrows the bytes, which the caller owns.
        result(unsafe { ffi::ghostty_key_event_set_utf8(self.raw, raw) }).ok();
        self
    }
}

impl Drop for KeyEvent {
    fn drop(&mut self) {
        // SAFETY: the handle is live exactly once here (NULL tolerated).
        unsafe { ffi::ghostty_key_event_free(self.raw) };
    }
}

pub struct KeyEncoder {
    raw: ffi::GhosttyKeyEncoder,
}

// SAFETY: the C encoder owns its own state; moving is safe.
unsafe impl Send for KeyEncoder {}

impl Default for KeyEncoder {
    fn default() -> Self {
        Self::new().unwrap_or(Self {
            raw: ptr::null_mut(),
        })
    }
}

impl KeyEncoder {
    pub fn new() -> Result<Self, Error> {
        let mut raw: ffi::GhosttyKeyEncoder = ptr::null_mut();
        // SAFETY: `encoder` is a valid encoder slot.
        result(unsafe { ffi::ghostty_key_encoder_new(ptr::null(), &mut raw) })?;
        Ok(Self { raw })
    }

    pub fn kitty_flags(&mut self, flags: KittyKeyFlags) -> Result<(), Error> {
        self.set(
            ffi::GHOSTTY_KEY_ENCODER_OPT_KITTY_FLAGS,
            (&flags as *const u8).cast(),
        )
    }

    pub fn macos_option_as_alt(&mut self, mode: OptionAsAlt) -> Result<(), Error> {
        let raw = match mode {
            OptionAsAlt::False => ffi::GHOSTTY_OPTION_AS_ALT_FALSE,
            OptionAsAlt::True => ffi::GHOSTTY_OPTION_AS_ALT_TRUE,
            OptionAsAlt::Left => ffi::GHOSTTY_OPTION_AS_ALT_LEFT,
            OptionAsAlt::Right => ffi::GHOSTTY_OPTION_AS_ALT_RIGHT,
        };
        self.set(
            ffi::GHOSTTY_KEY_ENCODER_OPT_MACOS_OPTION_AS_ALT,
            (&raw as *const ffi::GhosttyOptionAsAlt).cast(),
        )
    }

    fn set(
        &mut self,
        option: ffi::GhosttyKeyEncoderOption,
        value: *const std::ffi::c_void,
    ) -> Result<(), Error> {
        // SAFETY: each value pointer passed matches the option's documented
        // type; `value` itself is never dereferenced by this method.
        result(unsafe { ffi::ghostty_key_encoder_set(self.raw, option, value) })
    }

    pub fn set_from_terminal(&mut self, terminal: &Terminal) -> Result<(), Error> {
        // SAFETY: both handles are live.
        result(unsafe { ffi::ghostty_key_encoder_set_from_terminal(self.raw, terminal.handle) })
    }

    pub fn encode(&mut self, event: &KeyEvent) -> Result<Vec<u8>, Error> {
        encode_buf(|buf, len, written| {
            // SAFETY: buf/len/written describe an owned, mutable buffer.
            unsafe { ffi::ghostty_key_encoder_encode(self.raw, event.raw, buf, len, written) }
        })
    }
}

impl Drop for KeyEncoder {
    fn drop(&mut self) {
        // SAFETY: the handle is live exactly once here.
        unsafe { ffi::ghostty_key_encoder_free(self.raw) };
    }
}

pub(crate) fn encode_buf(
    call: impl Fn(*mut u8, usize, *mut usize) -> ffi::GhosttyResult,
) -> Result<Vec<u8>, Error> {
    let mut needed: usize = 0;
    // SAFETY: a NULL buffer with length zero is a documented size query.
    let mut code = call(ptr::null_mut(), 0, &mut needed);
    if code == ffi::GHOSTTY_OUT_OF_SPACE {
        let mut buf = vec![0_u8; needed];
        let mut written: usize = 0;
        // SAFETY: buf/len/written describe an owned, mutable buffer.
        code = call(buf.as_mut_ptr(), buf.len(), &mut written);
        result(code)?;
        buf.truncate(written);
        return Ok(buf);
    }
    result(code)?;
    Ok(Vec::new())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MouseAction {
    Press,
    Release,
    Motion,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    Four,
    Five,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TrackingMode {
    None,
    X10,
    Normal,
    Button,
    Any,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MouseFormat {
    X10,
    Utf8,
    Sgr,
    Urxvt,
    SgrPixels,
}

pub struct MouseEvent {
    raw: ffi::GhosttyMouseEvent,
}

// SAFETY: the C event owns its own state; moving is safe.
unsafe impl Send for MouseEvent {}

impl Default for MouseEvent {
    fn default() -> Self {
        Self::new().unwrap_or(Self {
            raw: ptr::null_mut(),
        })
    }
}

impl MouseEvent {
    pub fn new() -> Result<Self, Error> {
        let mut raw: ffi::GhosttyMouseEvent = ptr::null_mut();
        // SAFETY: `event` is a valid mouse event slot.
        result(unsafe { ffi::ghostty_mouse_event_new(ptr::null(), &mut raw) })?;
        Ok(Self { raw })
    }

    pub fn action(&mut self, action: MouseAction) -> &mut Self {
        let raw = match action {
            MouseAction::Release => ffi::GHOSTTY_MOUSE_ACTION_RELEASE,
            MouseAction::Motion => ffi::GHOSTTY_MOUSE_ACTION_MOTION,
            MouseAction::Press => ffi::GHOSTTY_MOUSE_ACTION_PRESS,
        };
        // SAFETY: the handle is live and the action in range.
        result(unsafe { ffi::ghostty_mouse_event_set_action(self.raw, raw) }).ok();
        self
    }

    pub fn button(&mut self, button: MouseButton) -> &mut Self {
        let raw = match button {
            MouseButton::Left => ffi::GHOSTTY_MOUSE_BUTTON_LEFT,
            MouseButton::Right => ffi::GHOSTTY_MOUSE_BUTTON_RIGHT,
            MouseButton::Middle => ffi::GHOSTTY_MOUSE_BUTTON_MIDDLE,
            MouseButton::Four => ffi::GHOSTTY_MOUSE_BUTTON_FOUR,
            MouseButton::Five => ffi::GHOSTTY_MOUSE_BUTTON_FIVE,
        };
        // SAFETY: the handle is live and the button in range.
        result(unsafe { ffi::ghostty_mouse_event_set_button(self.raw, raw) }).ok();
        self
    }

    pub fn no_button(&mut self) -> &mut Self {
        // SAFETY: the handle is live.
        result(unsafe { ffi::ghostty_mouse_event_clear_button(self.raw) }).ok();
        self
    }

    pub fn mods(&mut self, mods: Mods) -> &mut Self {
        // SAFETY: the handle is live.
        result(unsafe { ffi::ghostty_mouse_event_set_mods(self.raw, mods) }).ok();
        self
    }

    pub fn position(&mut self, x: f32, y: f32) -> &mut Self {
        let raw = ffi::GhosttyMousePosition { x, y };
        // SAFETY: the handle is live.
        result(unsafe { ffi::ghostty_mouse_event_set_position(self.raw, raw) }).ok();
        self
    }
}

impl Drop for MouseEvent {
    fn drop(&mut self) {
        // SAFETY: the handle is live exactly once here.
        unsafe { ffi::ghostty_mouse_event_free(self.raw) };
    }
}

pub struct MouseEncoder {
    raw: ffi::GhosttyMouseEncoder,
}

// SAFETY: the C encoder owns its own state; moving is safe.
unsafe impl Send for MouseEncoder {}

impl Default for MouseEncoder {
    fn default() -> Self {
        Self::new().unwrap_or(Self {
            raw: ptr::null_mut(),
        })
    }
}

impl MouseEncoder {
    pub fn new() -> Result<Self, Error> {
        let mut raw: ffi::GhosttyMouseEncoder = ptr::null_mut();
        // SAFETY: `encoder` is a valid encoder slot.
        result(unsafe { ffi::ghostty_mouse_encoder_new(ptr::null(), &mut raw) })?;
        Ok(Self { raw })
    }

    pub fn set_from_terminal(&mut self, terminal: &Terminal) -> Result<(), Error> {
        // SAFETY: both handles are live.
        result(unsafe { ffi::ghostty_mouse_encoder_set_from_terminal(self.raw, terminal.handle) })
    }

    pub fn tracking(&mut self, mode: TrackingMode) -> Result<(), Error> {
        let raw = match mode {
            TrackingMode::None => ffi::GHOSTTY_MOUSE_TRACKING_NONE,
            TrackingMode::X10 => ffi::GHOSTTY_MOUSE_TRACKING_X10,
            TrackingMode::Normal => ffi::GHOSTTY_MOUSE_TRACKING_NORMAL,
            TrackingMode::Button => ffi::GHOSTTY_MOUSE_TRACKING_BUTTON,
            TrackingMode::Any => ffi::GHOSTTY_MOUSE_TRACKING_ANY,
        };
        // SAFETY: the value matches the option's documented type.
        result(unsafe {
            ffi::ghostty_mouse_encoder_set(
                self.raw,
                ffi::GHOSTTY_MOUSE_ENCODER_OPT_EVENT,
                (&raw as *const i32).cast(),
            )
        })
    }

    pub fn format(&mut self, format: MouseFormat) -> Result<(), Error> {
        let raw = match format {
            MouseFormat::X10 => ffi::GHOSTTY_MOUSE_FORMAT_X10,
            MouseFormat::Utf8 => ffi::GHOSTTY_MOUSE_FORMAT_UTF8,
            MouseFormat::Sgr => ffi::GHOSTTY_MOUSE_FORMAT_SGR,
            MouseFormat::Urxvt => ffi::GHOSTTY_MOUSE_FORMAT_URXVT,
            MouseFormat::SgrPixels => ffi::GHOSTTY_MOUSE_FORMAT_SGR_PIXELS,
        };
        // SAFETY: the value matches the option's documented type.
        result(unsafe {
            ffi::ghostty_mouse_encoder_set(
                self.raw,
                ffi::GHOSTTY_MOUSE_ENCODER_OPT_FORMAT,
                (&raw as *const i32).cast(),
            )
        })
    }

    pub fn size(
        &mut self,
        screen_width: u32,
        screen_height: u32,
        cell_width: u32,
        cell_height: u32,
    ) -> Result<(), Error> {
        self.size_with_padding(
            screen_width,
            screen_height,
            cell_width,
            cell_height,
            0,
            0,
            0,
            0,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn size_with_padding(
        &mut self,
        screen_width: u32,
        screen_height: u32,
        cell_width: u32,
        cell_height: u32,
        padding_top: u32,
        padding_bottom: u32,
        padding_right: u32,
        padding_left: u32,
    ) -> Result<(), Error> {
        let raw = ffi::GhosttyMouseEncoderSize {
            size: size_of::<ffi::GhosttyMouseEncoderSize>(),
            screen_width,
            screen_height,
            cell_width,
            cell_height,
            padding_top,
            padding_bottom,
            padding_right,
            padding_left,
        };
        // SAFETY: the value matches the option's documented type.
        result(unsafe {
            ffi::ghostty_mouse_encoder_set(
                self.raw,
                ffi::GHOSTTY_MOUSE_ENCODER_OPT_SIZE,
                (&raw as *const ffi::GhosttyMouseEncoderSize).cast(),
            )
        })
    }

    pub fn any_button_pressed(&mut self, pressed: bool) -> Result<(), Error> {
        // SAFETY: the value pointer matches the option's documented `bool` type.
        result(unsafe {
            ffi::ghostty_mouse_encoder_set(
                self.raw,
                ffi::GHOSTTY_MOUSE_ENCODER_OPT_ANY_BUTTON_PRESSED,
                (&pressed as *const bool).cast(),
            )
        })
    }

    pub fn track_last_cell(&mut self, enabled: bool) -> Result<(), Error> {
        // SAFETY: the value pointer matches the option's documented `bool` type.
        result(unsafe {
            ffi::ghostty_mouse_encoder_set(
                self.raw,
                ffi::GHOSTTY_MOUSE_ENCODER_OPT_TRACK_LAST_CELL,
                (&enabled as *const bool).cast(),
            )
        })
    }

    pub fn encode(&mut self, event: &MouseEvent) -> Result<Vec<u8>, Error> {
        encode_buf(|buf, len, written| {
            // SAFETY: buf/len/written describe an owned, mutable buffer.
            unsafe { ffi::ghostty_mouse_encoder_encode(self.raw, event.raw, buf, len, written) }
        })
    }
}

impl Drop for MouseEncoder {
    fn drop(&mut self) {
        // SAFETY: the handle is live exactly once here.
        unsafe { ffi::ghostty_mouse_encoder_free(self.raw) };
    }
}
