//! Font configuration: validation, family resolution against the loaded
//! system fonts, and the cell metrics one resolved family measures into.

use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, Weight, Wrap};

use crate::error::RenderError;
use crate::types::{CellMetrics, FontConfig};

pub(crate) fn validate_font(font: &FontConfig) -> Result<(), RenderError> {
    if !font.size_pt.is_finite()
        || font.size_pt <= 0.0
        || !font.line_height.is_finite()
        || font.line_height <= 0.0
        || !font.dpr.is_finite()
        || font.dpr <= 0.0
    {
        return Err(RenderError::InvalidFont {
            size_pt: font.size_pt,
            line_height: font.line_height,
            dpr: font.dpr,
        });
    }
    Ok(())
}

/// The first family among the requested name and the common terminal
/// monospace fallbacks that the system font database actually carries.
pub(crate) fn resolve_font_family(font_system: &FontSystem, requested: &str) -> Option<String> {
    let db = font_system.db();
    let candidates = [
        requested,
        "JetBrains Mono",
        "SF Mono",
        "Menlo",
        "DejaVu Sans Mono",
        "Liberation Mono",
        "Courier New",
    ];
    for name in candidates {
        if name.is_empty() {
            continue;
        }
        let query = cosmic_text::fontdb::Query {
            families: &[Family::Name(name)],
            ..Default::default()
        };
        if db.query(&query).is_some() {
            return Some(name.to_owned());
        }
    }
    None
}

/// Shape one reference glyph and read off the cell grid the family's advance
/// width, baseline and decoration offsets measure into.
pub(crate) fn measure_metrics(
    font_system: &mut FontSystem,
    font: &FontConfig,
    resolved_family: Option<&str>,
) -> CellMetrics {
    let font_size_px = (font.size_pt * font.dpr).max(1.0);
    let cell_height_px = (font_size_px * font.line_height).round().max(1.0);
    let family = match resolved_family {
        Some(name) => Family::Name(name),
        None => Family::Monospace,
    };
    let attrs = Attrs::new()
        .family(family)
        .weight(Weight(font.weight.clamp(100, 900)));

    let mut buf = Buffer::new(font_system, Metrics::new(font_size_px, cell_height_px));
    buf.set_wrap(Wrap::None);
    buf.set_text("M", &attrs, Shaping::Advanced, None);
    buf.shape_until_scroll(font_system, false);

    let mut advance = (font_size_px * 0.6).round();
    let mut baseline = (cell_height_px * 0.78).round();
    if let Some(run) = buf.layout_runs().next() {
        if let Some(first) = run.glyphs.first()
            && first.w.is_finite()
            && first.w > 0.0
        {
            advance = first.w;
        }
        if run.line_y.is_finite() && run.line_y > 0.0 {
            baseline = run
                .line_y
                .clamp(cell_height_px * 0.60, cell_height_px * 0.90);
        }
    }

    let cell_width_px = (advance + font.letter_spacing * font.dpr).round().max(1.0);
    let underline_thickness_px = (font.dpr * 1.0).round().max(1.0);
    let underline_offset_px =
        (baseline + (2.0 * font.dpr).round()).min(cell_height_px - underline_thickness_px);
    let strikethrough_offset_px = (baseline - font_size_px * 0.30).round().max(1.0);

    CellMetrics {
        cell_width_px,
        cell_height_px,
        baseline_px: baseline.round(),
        underline_offset_px,
        underline_thickness_px,
        strikethrough_offset_px,
        dpr: font.dpr,
    }
}
