use std::sync::{Arc, OnceLock};

use cosmic_text::fontdb::{Database, ID, Query, Source};
use cosmic_text::{Family, FontSystem, Style, Weight};

use crate::error::RenderError;
use crate::types::{CellMetrics, FontConfig};

const BUNDLED_FAMILY: &str = "Fira Code";

const BUNDLED_FACES: [&[u8]; 3] = [
    include_bytes!("../../../apps/desktop/public/fonts/fira-code/FiraCode-Light.woff2"),
    include_bytes!("../../../apps/desktop/public/fonts/fira-code/FiraCode-Regular.woff2"),
    include_bytes!("../../../apps/desktop/public/fonts/fira-code/FiraCode-Bold.woff2"),
];

#[cfg(target_os = "macos")]
const UI_MONOSPACE: &[&str] = &[".SF NS Mono", "SF Mono"];
#[cfg(not(target_os = "macos"))]
const UI_MONOSPACE: &[&str] = &[];

#[cfg(target_os = "macos")]
const MONOSPACE: &[&str] = &["Menlo", "Monaco", "Courier"];
#[cfg(target_os = "windows")]
const MONOSPACE: &[&str] = &["Consolas", "Courier New"];
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const MONOSPACE: &[&str] = &["DejaVu Sans Mono", "Liberation Mono", "Noto Sans Mono"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ResolvedFamily {
    pub(crate) name: String,
    /// The families the list names before the one drawn, none of which this computer has.
    pub(crate) missing: Vec<String>,
}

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

fn bundled_fonts() -> Result<&'static [Source], RenderError> {
    static FONTS: OnceLock<Result<Vec<Source>, String>> = OnceLock::new();
    FONTS
        .get_or_init(|| {
            BUNDLED_FACES
                .iter()
                .map(|woff2| {
                    let ttf =
                        wuff::decompress_woff2(woff2).map_err(|error| format!("{error:?}"))?;
                    Ok(Source::Binary(Arc::new(ttf)))
                })
                .collect()
        })
        .as_deref()
        .map_err(|error| RenderError::BundledFont(error.clone()))
}

pub(crate) fn font_system() -> Result<FontSystem, RenderError> {
    let bundled = bundled_fonts()?;
    let mut fonts = FontSystem::new();
    let db = fonts.db_mut();
    let installed: Vec<_> = db
        .faces()
        .filter(|face| face.families.iter().any(|(name, _)| name == BUNDLED_FAMILY))
        .map(|face| face.id)
        .collect();
    for id in installed {
        db.remove_face(id);
    }
    for source in bundled {
        db.load_font_source(source.clone());
    }
    Ok(fonts)
}

fn installed_name(db: &Database, wanted: &str) -> Option<String> {
    db.faces()
        .flat_map(|face| &face.families)
        .find(|(name, _)| name.eq_ignore_ascii_case(wanted))
        .map(|(name, _)| name.clone())
}

struct ListedFamily {
    name: String,
    quoted: bool,
}

fn listed_families(list: &str) -> Vec<ListedFamily> {
    let mut families = Vec::new();
    let mut name = String::new();
    let mut quoted = false;
    let mut open: Option<char> = None;
    for ch in list.chars().chain([',']) {
        match (open, ch) {
            (Some(quote), _) if ch == quote => open = None,
            (None, '"' | '\'') => {
                open = Some(ch);
                quoted = true;
            }
            (None, ',') => {
                let trimmed = name.trim();
                if !trimmed.is_empty() {
                    families.push(ListedFamily {
                        name: trimmed.to_owned(),
                        quoted,
                    });
                }
                name.clear();
                quoted = false;
            }
            _ => name.push(ch),
        }
    }
    families
}

pub(crate) fn resolve_font_family(db: &Database, list: &str) -> ResolvedFamily {
    let first_of = |names: &[&str]| names.iter().find_map(|name| installed_name(db, name));
    let mut missing = Vec::new();
    for family in listed_families(list) {
        let found = match family.name.to_ascii_lowercase().as_str() {
            "ui-monospace" if !family.quoted => first_of(UI_MONOSPACE),
            "monospace" if !family.quoted => first_of(MONOSPACE),
            _ => {
                let found = installed_name(db, &family.name);
                if found.is_none() {
                    missing.push(family.name);
                }
                found
            }
        };
        if let Some(name) = found {
            return ResolvedFamily { name, missing };
        }
    }
    ResolvedFamily {
        name: first_of(MONOSPACE).unwrap_or_else(|| BUNDLED_FAMILY.to_owned()),
        missing,
    }
}

fn face_id(db: &Database, family: &str, weight: Weight, style: Style) -> Option<ID> {
    db.query(&Query {
        families: &[Family::Name(family)],
        weight,
        style,
        ..Query::default()
    })
}

/// The weight to ask `cosmic-text` for so that it draws the face CSS font matching picks. It takes
/// a static face only at the face's own weight.
pub(crate) fn face_weight(
    font_system: &mut FontSystem,
    family: &str,
    weight: Weight,
    italic: bool,
) -> Weight {
    let style = if italic { Style::Italic } else { Style::Normal };
    let Some(id) = face_id(font_system.db(), family, weight, style) else {
        return weight;
    };
    let own = font_system.db().face(id).map_or(weight, |face| face.weight);
    let Some(font) = font_system.get_font(id, weight) else {
        return own;
    };
    font.as_swash()
        .variations()
        .find_by_tag(u32::from_be_bytes(*b"wght"))
        .map_or(own, |axis| {
            let clamped = f32::from(weight.0).clamp(axis.min_value(), axis.max_value());
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            Weight(clamped as u16)
        })
}

/// The JS number that `value` was before it became an `f32`.
fn js_number(value: f32) -> f64 {
    value
        .to_string()
        .parse()
        .unwrap_or_else(|_| f64::from(value))
}

fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

struct FaceUnits {
    per_em: f64,
    advance: f64,
    ascent: f64,
    descent: f64,
}

fn face_units(font_system: &mut FontSystem, family: &str, weight: Weight) -> Option<FaceUnits> {
    let id = face_id(font_system.db(), family, weight, Style::Normal)?;
    let font = font_system.get_font(id, weight)?;
    let metrics = font.metrics();
    let face = font.as_swash();
    let glyph = face.charmap().map('W');
    Some(FaceUnits {
        per_em: f64::from(metrics.units_per_em),
        advance: f64::from(face.glyph_metrics(&[]).advance_width(glyph)),
        ascent: f64::from(metrics.ascent),
        descent: f64::from(metrics.descent.abs()),
    })
    .filter(|units| units.per_em > 0.0 && units.advance > 0.0)
}

/// Cell sizes as xterm.js computes them (`CharSizeService` and `WebglRenderer._updateDimensions`).
#[allow(clippy::cast_possible_truncation)]
pub(crate) fn measure_metrics(
    font_system: &mut FontSystem,
    font: &FontConfig,
    family: &str,
) -> CellMetrics {
    let size = js_number(font.size_pt);
    let dpr = js_number(font.dpr);
    let spacing = js_number(font.letter_spacing);
    let units = face_units(font_system, family, Weight(font.weight)).unwrap_or(FaceUnits {
        per_em: 1.0,
        advance: 0.6,
        ascent: 0.93,
        descent: 0.25,
    });
    let px = |units_len: f64, size: f64| units_len * size / units.per_em;

    let char_width = (px(units.advance, size) * dpr).floor().max(1.0);
    let line = js_round(px(units.ascent, size)) + js_round(px(units.descent, size));
    let char_height = (line * dpr).ceil().max(1.0);
    let cell_height = (char_height * js_number(font.line_height)).floor().max(1.0);
    let char_top = js_round((cell_height - char_height) / 2.0);
    let cell_width = (char_width + js_round(spacing)).max(1.0);
    let baseline = char_top + char_height - js_round(px(units.descent, size * dpr));

    let underline = (size * dpr / 15.0).floor().max(1.0);
    let strikethrough = (size * dpr / 10.0).floor().max(1.0);
    let underline_top = char_top + char_height - (underline / 2.0).ceil();
    let strikethrough_top = char_top + (char_height / 2.0).floor() - (strikethrough / 2.0).ceil();

    CellMetrics {
        cell_width_px: cell_width as f32,
        cell_height_px: cell_height as f32,
        baseline_px: baseline as f32,
        glyph_left_px: (spacing / 2.0).floor() as f32,
        underline_offset_px: underline_top.min(cell_height - underline).max(0.0) as f32,
        underline_thickness_px: underline as f32,
        strikethrough_offset_px: strikethrough_top.max(0.0) as f32,
        strikethrough_thickness_px: strikethrough as f32,
        dpr: font.dpr,
    }
}
