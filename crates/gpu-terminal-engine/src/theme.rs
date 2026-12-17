use ghostty_vt::{ColorScheme, Rgb, Terminal};
use gpu_terminal_host::contract::{Rgba, ThemePalette};

use crate::EngineError;

#[must_use]
pub fn default_theme_palette() -> ThemePalette {
    let rgb = |r, g, b| Rgba { r, g, b, a: 255 };
    ThemePalette {
        fg: rgb(228, 228, 231),
        bg: rgb(24, 24, 27),
        cursor: rgb(228, 228, 231),
        selection_bg: rgb(63, 63, 70),
        selection_fg: None,
        ansi: [
            rgb(24, 24, 27),
            rgb(239, 68, 68),
            rgb(34, 197, 94),
            rgb(234, 179, 8),
            rgb(59, 130, 246),
            rgb(168, 85, 247),
            rgb(6, 182, 212),
            rgb(228, 228, 231),
            rgb(113, 113, 122),
            rgb(248, 113, 113),
            rgb(74, 222, 128),
            rgb(250, 204, 21),
            rgb(96, 165, 250),
            rgb(192, 132, 252),
            rgb(34, 211, 238),
            rgb(250, 250, 250),
        ],
    }
}

#[must_use]
pub fn renderer_rgba(color: Rgba) -> gpu_renderer::Rgba {
    gpu_renderer::Rgba::new(color.r, color.g, color.b, color.a)
}

#[must_use]
pub fn renderer_theme(theme: &ThemePalette) -> gpu_renderer::ThemePalette {
    gpu_renderer::ThemePalette {
        fg: renderer_rgba(theme.fg),
        bg: renderer_rgba(theme.bg),
        cursor: renderer_rgba(theme.cursor),
        selection_bg: renderer_rgba(theme.selection_bg),
        selection_fg: theme.selection_fg.map(renderer_rgba),
        ansi: theme.ansi.map(renderer_rgba),
    }
}

fn vt_rgb(color: Rgba) -> Rgb {
    Rgb::new(color.r, color.g, color.b)
}

#[must_use]
pub fn color_scheme(theme: &ThemePalette) -> ColorScheme {
    let luma =
        u32::from(theme.bg.r) * 299 + u32::from(theme.bg.g) * 587 + u32::from(theme.bg.b) * 114;
    if luma < 128_000 {
        ColorScheme::Dark
    } else {
        ColorScheme::Light
    }
}

pub fn apply(terminal: &mut Terminal, theme: &ThemePalette) -> Result<(), EngineError> {
    terminal.set_default_colors(
        vt_rgb(theme.fg),
        vt_rgb(theme.bg),
        vt_rgb(theme.cursor),
        &theme.ansi.map(vt_rgb),
    )?;
    Ok(())
}
