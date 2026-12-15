//! Applying a `ThemePalette` to the `ghostty_vt::Terminal` palette state.

use ghostty_vt::{ColorScheme, Rgb, Terminal};
use gpu_terminal_host::contract::{Rgba, ThemePalette};

/// Background luminance decides the `DECTBCS`-style color-scheme reply for OSC 10/11 queries.
pub(crate) fn color_scheme_for_bg(bg: Rgba) -> ColorScheme {
    let lum = 0.2126 * f32::from(bg.r) + 0.7152 * f32::from(bg.g) + 0.0722 * f32::from(bg.b);
    if lum > 128.0 {
        ColorScheme::Light
    } else {
        ColorScheme::Dark
    }
}

/// Push foreground/background/cursor/ANSI-16 defaults into the terminal palette.
pub(crate) fn apply_terminal_theme(terminal: &mut Terminal, theme: &ThemePalette) {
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
