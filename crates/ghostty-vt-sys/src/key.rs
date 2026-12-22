use std::ffi::c_void;

pub type GhosttyKeyAction = i32;
pub const GHOSTTY_KEY_ACTION_RELEASE: GhosttyKeyAction = 0;
pub const GHOSTTY_KEY_ACTION_PRESS: GhosttyKeyAction = 1;
pub const GHOSTTY_KEY_ACTION_REPEAT: GhosttyKeyAction = 2;

pub type GhosttyMods = u16;
pub const GHOSTTY_MODS_SHIFT: GhosttyMods = 1 << 0;
pub const GHOSTTY_MODS_CTRL: GhosttyMods = 1 << 1;
pub const GHOSTTY_MODS_ALT: GhosttyMods = 1 << 2;
pub const GHOSTTY_MODS_SUPER: GhosttyMods = 1 << 3;
pub const GHOSTTY_MODS_CAPS_LOCK: GhosttyMods = 1 << 4;
pub const GHOSTTY_MODS_NUM_LOCK: GhosttyMods = 1 << 5;

pub type GhosttyKey = i32;
pub const GHOSTTY_KEY_UNIDENTIFIED: GhosttyKey = 0;
pub const GHOSTTY_KEY_BACKQUOTE: GhosttyKey = 1;
pub const GHOSTTY_KEY_BACKSLASH: GhosttyKey = 2;
pub const GHOSTTY_KEY_BRACKET_LEFT: GhosttyKey = 3;
pub const GHOSTTY_KEY_BRACKET_RIGHT: GhosttyKey = 4;
pub const GHOSTTY_KEY_COMMA: GhosttyKey = 5;
pub const GHOSTTY_KEY_DIGIT_0: GhosttyKey = 6;
pub const GHOSTTY_KEY_DIGIT_1: GhosttyKey = 7;
pub const GHOSTTY_KEY_DIGIT_2: GhosttyKey = 8;
pub const GHOSTTY_KEY_DIGIT_3: GhosttyKey = 9;
pub const GHOSTTY_KEY_DIGIT_4: GhosttyKey = 10;
pub const GHOSTTY_KEY_DIGIT_5: GhosttyKey = 11;
pub const GHOSTTY_KEY_DIGIT_6: GhosttyKey = 12;
pub const GHOSTTY_KEY_DIGIT_7: GhosttyKey = 13;
pub const GHOSTTY_KEY_DIGIT_8: GhosttyKey = 14;
pub const GHOSTTY_KEY_DIGIT_9: GhosttyKey = 15;
pub const GHOSTTY_KEY_EQUAL: GhosttyKey = 16;
pub const GHOSTTY_KEY_INTL_BACKSLASH: GhosttyKey = 17;
pub const GHOSTTY_KEY_A: GhosttyKey = 20;
pub const GHOSTTY_KEY_B: GhosttyKey = 21;
pub const GHOSTTY_KEY_C: GhosttyKey = 22;
pub const GHOSTTY_KEY_D: GhosttyKey = 23;
pub const GHOSTTY_KEY_E: GhosttyKey = 24;
pub const GHOSTTY_KEY_F: GhosttyKey = 25;
pub const GHOSTTY_KEY_G: GhosttyKey = 26;
pub const GHOSTTY_KEY_H: GhosttyKey = 27;
pub const GHOSTTY_KEY_I: GhosttyKey = 28;
pub const GHOSTTY_KEY_J: GhosttyKey = 29;
pub const GHOSTTY_KEY_K: GhosttyKey = 30;
pub const GHOSTTY_KEY_L: GhosttyKey = 31;
pub const GHOSTTY_KEY_M: GhosttyKey = 32;
pub const GHOSTTY_KEY_N: GhosttyKey = 33;
pub const GHOSTTY_KEY_O: GhosttyKey = 34;
pub const GHOSTTY_KEY_P: GhosttyKey = 35;
pub const GHOSTTY_KEY_Q: GhosttyKey = 36;
pub const GHOSTTY_KEY_R: GhosttyKey = 37;
pub const GHOSTTY_KEY_S: GhosttyKey = 38;
pub const GHOSTTY_KEY_T: GhosttyKey = 39;
pub const GHOSTTY_KEY_U: GhosttyKey = 40;
pub const GHOSTTY_KEY_V: GhosttyKey = 41;
pub const GHOSTTY_KEY_W: GhosttyKey = 42;
pub const GHOSTTY_KEY_X: GhosttyKey = 43;
pub const GHOSTTY_KEY_Y: GhosttyKey = 44;
pub const GHOSTTY_KEY_Z: GhosttyKey = 45;
pub const GHOSTTY_KEY_MINUS: GhosttyKey = 46;
pub const GHOSTTY_KEY_PERIOD: GhosttyKey = 47;
pub const GHOSTTY_KEY_QUOTE: GhosttyKey = 48;
pub const GHOSTTY_KEY_SEMICOLON: GhosttyKey = 49;
pub const GHOSTTY_KEY_SLASH: GhosttyKey = 50;
pub const GHOSTTY_KEY_BACKSPACE: GhosttyKey = 53;
pub const GHOSTTY_KEY_ENTER: GhosttyKey = 58;
pub const GHOSTTY_KEY_SPACE: GhosttyKey = 63;
pub const GHOSTTY_KEY_TAB: GhosttyKey = 64;
pub const GHOSTTY_KEY_DELETE: GhosttyKey = 68;
pub const GHOSTTY_KEY_END: GhosttyKey = 69;
pub const GHOSTTY_KEY_HOME: GhosttyKey = 71;
pub const GHOSTTY_KEY_INSERT: GhosttyKey = 72;
pub const GHOSTTY_KEY_PAGE_DOWN: GhosttyKey = 73;
pub const GHOSTTY_KEY_PAGE_UP: GhosttyKey = 74;
pub const GHOSTTY_KEY_ARROW_DOWN: GhosttyKey = 75;
pub const GHOSTTY_KEY_ARROW_LEFT: GhosttyKey = 76;
pub const GHOSTTY_KEY_ARROW_RIGHT: GhosttyKey = 77;
pub const GHOSTTY_KEY_ARROW_UP: GhosttyKey = 78;
pub const GHOSTTY_KEY_NUMPAD_0: GhosttyKey = 80;
pub const GHOSTTY_KEY_NUMPAD_1: GhosttyKey = 81;
pub const GHOSTTY_KEY_NUMPAD_2: GhosttyKey = 82;
pub const GHOSTTY_KEY_NUMPAD_3: GhosttyKey = 83;
pub const GHOSTTY_KEY_NUMPAD_4: GhosttyKey = 84;
pub const GHOSTTY_KEY_NUMPAD_5: GhosttyKey = 85;
pub const GHOSTTY_KEY_NUMPAD_6: GhosttyKey = 86;
pub const GHOSTTY_KEY_NUMPAD_7: GhosttyKey = 87;
pub const GHOSTTY_KEY_NUMPAD_8: GhosttyKey = 88;
pub const GHOSTTY_KEY_NUMPAD_9: GhosttyKey = 89;
pub const GHOSTTY_KEY_NUMPAD_ADD: GhosttyKey = 90;
pub const GHOSTTY_KEY_NUMPAD_CLEAR: GhosttyKey = 92;
pub const GHOSTTY_KEY_NUMPAD_DECIMAL: GhosttyKey = 95;
pub const GHOSTTY_KEY_NUMPAD_DIVIDE: GhosttyKey = 96;
pub const GHOSTTY_KEY_NUMPAD_ENTER: GhosttyKey = 97;
pub const GHOSTTY_KEY_NUMPAD_EQUAL: GhosttyKey = 98;
pub const GHOSTTY_KEY_NUMPAD_MULTIPLY: GhosttyKey = 104;
pub const GHOSTTY_KEY_NUMPAD_SUBTRACT: GhosttyKey = 107;
pub const GHOSTTY_KEY_ESCAPE: GhosttyKey = 120;
pub const GHOSTTY_KEY_F1: GhosttyKey = 121;
pub const GHOSTTY_KEY_F2: GhosttyKey = 122;
pub const GHOSTTY_KEY_F3: GhosttyKey = 123;
pub const GHOSTTY_KEY_F4: GhosttyKey = 124;
pub const GHOSTTY_KEY_F5: GhosttyKey = 125;
pub const GHOSTTY_KEY_F6: GhosttyKey = 126;
pub const GHOSTTY_KEY_F7: GhosttyKey = 127;
pub const GHOSTTY_KEY_F8: GhosttyKey = 128;
pub const GHOSTTY_KEY_F9: GhosttyKey = 129;
pub const GHOSTTY_KEY_F10: GhosttyKey = 130;
pub const GHOSTTY_KEY_F11: GhosttyKey = 131;
pub const GHOSTTY_KEY_F12: GhosttyKey = 132;
pub const GHOSTTY_KEY_F13: GhosttyKey = 133;
pub const GHOSTTY_KEY_F14: GhosttyKey = 134;
pub const GHOSTTY_KEY_F15: GhosttyKey = 135;
pub const GHOSTTY_KEY_F16: GhosttyKey = 136;
pub const GHOSTTY_KEY_F17: GhosttyKey = 137;
pub const GHOSTTY_KEY_F18: GhosttyKey = 138;
pub const GHOSTTY_KEY_F19: GhosttyKey = 139;
pub const GHOSTTY_KEY_F20: GhosttyKey = 140;

pub type GhosttyKittyKeyFlags = u8;
pub const GHOSTTY_KITTY_KEY_DISABLED: GhosttyKittyKeyFlags = 0;
pub const GHOSTTY_KITTY_KEY_DISAMBIGUATE: GhosttyKittyKeyFlags = 1 << 0;
pub const GHOSTTY_KITTY_KEY_REPORT_EVENTS: GhosttyKittyKeyFlags = 1 << 1;
pub const GHOSTTY_KITTY_KEY_REPORT_ALTERNATES: GhosttyKittyKeyFlags = 1 << 2;
pub const GHOSTTY_KITTY_KEY_REPORT_ALL: GhosttyKittyKeyFlags = 1 << 3;
pub const GHOSTTY_KITTY_KEY_REPORT_ASSOCIATED: GhosttyKittyKeyFlags = 1 << 4;
pub const GHOSTTY_KITTY_KEY_ALL: GhosttyKittyKeyFlags = GHOSTTY_KITTY_KEY_DISAMBIGUATE
    | GHOSTTY_KITTY_KEY_REPORT_EVENTS
    | GHOSTTY_KITTY_KEY_REPORT_ALTERNATES
    | GHOSTTY_KITTY_KEY_REPORT_ALL
    | GHOSTTY_KITTY_KEY_REPORT_ASSOCIATED;

pub type GhosttyOptionAsAlt = i32;
pub const GHOSTTY_OPTION_AS_ALT_FALSE: GhosttyOptionAsAlt = 0;
pub const GHOSTTY_OPTION_AS_ALT_TRUE: GhosttyOptionAsAlt = 1;
pub const GHOSTTY_OPTION_AS_ALT_LEFT: GhosttyOptionAsAlt = 2;
pub const GHOSTTY_OPTION_AS_ALT_RIGHT: GhosttyOptionAsAlt = 3;

pub type GhosttyKeyEncoderOption = i32;
pub const GHOSTTY_KEY_ENCODER_OPT_KITTY_FLAGS: GhosttyKeyEncoderOption = 6;
pub const GHOSTTY_KEY_ENCODER_OPT_MACOS_OPTION_AS_ALT: GhosttyKeyEncoderOption = 7;

use crate::types::*;

unsafe extern "C" {
    pub fn ghostty_key_event_new(
        allocator: *const GhosttyAllocator,
        event: *mut GhosttyKeyEvent,
    ) -> GhosttyResult;
    pub fn ghostty_key_event_free(event: GhosttyKeyEvent);
    pub fn ghostty_key_event_set_action(
        event: GhosttyKeyEvent,
        action: GhosttyKeyAction,
    ) -> GhosttyResult;
    pub fn ghostty_key_event_set_key(event: GhosttyKeyEvent, key: GhosttyKey) -> GhosttyResult;
    pub fn ghostty_key_event_set_mods(event: GhosttyKeyEvent, mods: GhosttyMods) -> GhosttyResult;
    pub fn ghostty_key_event_set_consumed_mods(
        event: GhosttyKeyEvent,
        consumed_mods: GhosttyMods,
    ) -> GhosttyResult;
    pub fn ghostty_key_event_set_utf8(event: GhosttyKeyEvent, utf8: GhosttyString)
    -> GhosttyResult;
    pub fn ghostty_key_event_set_unshifted_codepoint(
        event: GhosttyKeyEvent,
        codepoint: u32,
    ) -> GhosttyResult;
    pub fn ghostty_key_encoder_new(
        allocator: *const GhosttyAllocator,
        encoder: *mut GhosttyKeyEncoder,
    ) -> GhosttyResult;
    pub fn ghostty_key_encoder_free(encoder: GhosttyKeyEncoder);
    pub fn ghostty_key_encoder_set(
        encoder: GhosttyKeyEncoder,
        option: GhosttyKeyEncoderOption,
        value: *const c_void,
    ) -> GhosttyResult;
    pub fn ghostty_key_encoder_set_from_terminal(
        encoder: GhosttyKeyEncoder,
        terminal: GhosttyTerminal,
    ) -> GhosttyResult;
    pub fn ghostty_key_encoder_encode(
        encoder: GhosttyKeyEncoder,
        event: GhosttyKeyEvent,
        buf: *mut u8,
        buf_len: usize,
        out_written: *mut usize,
    ) -> GhosttyResult;
}
