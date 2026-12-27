use std::io::Write;

use ghostty_vt::{ColorOverrides, Cursor, CursorStyle, Error, Mode, Rgb, Terminal};

const RESET: &[u8] = b"\x1b[!p\x1b(B\x0f\x1b[r\x1b[4l\x1b[?6;69l\x1b[?7h";

const SWITCHES: [(Mode, u16); 7] = [
    (Mode::CursorKeys, 1),
    (Mode::ReverseColors, 5),
    (Mode::KeypadKeys, 66),
    (Mode::BackarrowKeyMode, 67),
    (Mode::FocusEvent, 1004),
    (Mode::MouseAlternateScroll, 1007),
    (Mode::BracketedPaste, 2004),
];

const MOUSE_EVENTS: [(Mode, u16); 4] = [
    (Mode::MouseEventAny, 1003),
    (Mode::MouseEventButton, 1002),
    (Mode::MouseEventNormal, 1000),
    (Mode::MouseEventX10, 9),
];

const MOUSE_FORMATS: [(Mode, u16); 4] = [
    (Mode::MouseFormatSgrPixels, 1016),
    (Mode::MouseFormatSgr, 1006),
    (Mode::MouseFormatUrxvt, 1015),
    (Mode::MouseFormatUtf8, 1005),
];

#[derive(PartialEq)]
pub(super) struct Modes {
    switches: [bool; SWITCHES.len()],
    mouse_event: Option<u16>,
    mouse_format: Option<u16>,
    kitty_keys: u8,
    other_keys: bool,
    colors: ColorOverrides,
}

impl Modes {
    pub(super) fn read(terminal: &Terminal) -> Result<Self, Error> {
        let on = |mode| terminal.mode(mode).unwrap_or(false);
        let strongest = |modes: [(Mode, u16); 4]| {
            modes
                .into_iter()
                .find(|(mode, _)| on(*mode))
                .map(|(_, code)| code)
        };
        Ok(Self {
            switches: SWITCHES.map(|(mode, _)| on(mode)),
            mouse_event: strongest(MOUSE_EVENTS),
            mouse_format: strongest(MOUSE_FORMATS),
            kitty_keys: terminal.kitty_keyboard_flags()?,
            other_keys: terminal.modify_other_keys()?,
            colors: terminal.color_overrides()?,
        })
    }

    pub(super) fn write_changes(&self, out: &mut Vec<u8>, sent: Option<&Self>) {
        let changed = |same: fn(&Self, &Self) -> bool| sent.is_none_or(|sent| !same(self, sent));
        if sent.is_none() {
            out.extend_from_slice(RESET);
        }
        for (index, ((_, code), on)) in SWITCHES.iter().zip(self.switches).enumerate() {
            if sent.and_then(|sent| sent.switches.get(index)) != Some(&on) {
                let _ = write!(out, "\x1b[?{code}{}", if on { 'h' } else { 'l' });
            }
        }
        if changed(|new, old| new.mouse_event == old.mouse_event) {
            choose(out, b"\x1b[?9;1000;1002;1003l", self.mouse_event);
        }
        if changed(|new, old| new.mouse_format == old.mouse_format) {
            choose(out, b"\x1b[?1005;1006;1015;1016l", self.mouse_format);
        }
        if changed(|new, old| new.kitty_keys == old.kitty_keys) {
            let _ = write!(out, "\x1b[={};1u", self.kitty_keys);
        }
        if changed(|new, old| new.other_keys == old.other_keys) {
            let _ = write!(out, "\x1b[>4;{}m", if self.other_keys { 2 } else { 0 });
        }
        if changed(|new, old| new.colors == old.colors) {
            write_colors(out, &self.colors);
        }
    }
}

fn choose(out: &mut Vec<u8>, none: &[u8], chosen: Option<u16>) {
    out.extend_from_slice(none);
    if let Some(code) = chosen {
        let _ = write!(out, "\x1b[?{code}h");
    }
}

fn write_colors(out: &mut Vec<u8>, colors: &ColorOverrides) {
    out.extend_from_slice(b"\x1b]104\x1b\\\x1b]110\x1b\\\x1b]111\x1b\\\x1b]112\x1b\\");
    let mut set = |osc: std::fmt::Arguments<'_>, Rgb { r, g, b }: Rgb| {
        let _ = write!(out, "\x1b]{osc};rgb:{r:02x}/{g:02x}/{b:02x}\x1b\\");
    };
    for (index, color) in &colors.palette {
        set(format_args!("4;{index}"), *color);
    }
    let dynamic = [colors.foreground, colors.background, colors.cursor];
    for (osc, color) in (10..).zip(dynamic) {
        if let Some(color) = color {
            set(format_args!("{osc}"), color);
        }
    }
}

pub(super) fn cursor_shape(cursor: &Cursor) -> u8 {
    let steady = match cursor.style {
        CursorStyle::Block | CursorStyle::BlockHollow if !cursor.blinking => return 0,
        CursorStyle::Block | CursorStyle::BlockHollow => 2,
        CursorStyle::Underline => 4,
        CursorStyle::Bar => 6,
    };
    steady - u8::from(cursor.blinking)
}
