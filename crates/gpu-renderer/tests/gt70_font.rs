use gpu_renderer::{
    CellFlags, CursorState, FontConfig, FrameSnapshot, GpuTerminalRenderer, RenderCell, RenderRow,
    Rgba, ThemePalette,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const DEFAULT_LIST: &str = "\"Fira Code\", ui-monospace, \"SF Mono\", Menlo, monospace";
const FG: Rgba = Rgba::rgb(220, 224, 232);
const NEAR_FG: Rgba = Rgba::rgb(220, 224, 231);

fn font(family: &str) -> FontConfig {
    FontConfig {
        family: family.to_owned(),
        size_pt: 13.0,
        line_height: 1.3,
        letter_spacing: 0.0,
        weight: 400,
        dpr: 2.0,
    }
}

fn ink(
    renderer: &mut GpuTerminalRenderer,
    text: &str,
    flags: CellFlags,
    last_fg: Rgba,
) -> Result<Vec<bool>, Box<dyn std::error::Error>> {
    let theme = ThemePalette::default();
    let last = text.chars().count().saturating_sub(1);
    let cells: Vec<RenderCell> = text
        .chars()
        .enumerate()
        .map(|(at, ch)| {
            let fg = if at == last { last_fg } else { FG };
            RenderCell::from_char(ch, fg, theme.bg).with_flags(flags)
        })
        .collect();
    let snapshot = FrameSnapshot {
        cols: u16::try_from(cells.len())?,
        rows: 1,
        dirty: true,
        theme,
        rows_data: vec![RenderRow {
            row_id: [1, 0],
            dirty: true,
            cells: cells.into(),
        }],
        cursor: CursorState::default(),
        images: Vec::new(),
        placements: Vec::new(),
        gutter_marks: Vec::new(),
    };
    let rgba = renderer.render_to_rgba(&snapshot)?;
    Ok(rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|[r, ..]| *r > 120)
        .collect())
}

fn joined(
    renderer: &mut GpuTerminalRenderer,
    text: &str,
) -> Result<bool, Box<dyn std::error::Error>> {
    let whole = ink(renderer, text, CellFlags::empty(), FG)?;
    let split = ink(renderer, text, CellFlags::empty(), NEAR_FG)?;
    Ok(whole != split)
}

#[test]
fn gt70_the_default_font_has_the_cells_the_page_gives_xterm() -> TestResult {
    // Size, DPR, then cell width, cell height and baseline as xterm.js in Chrome gave them at line height 1.3.
    let page = [
        (11.0, 1.0, 6.0, 16.0, 12.0),
        (12.0, 1.0, 7.0, 19.0, 13.0),
        (13.0, 1.0, 8.0, 20.0, 14.0),
        (14.0, 1.0, 8.0, 22.0, 16.0),
        (15.0, 1.0, 9.0, 24.0, 17.0),
        (16.0, 1.0, 9.0, 26.0, 18.0),
        (17.0, 1.0, 10.0, 27.0, 19.0),
        (18.0, 1.0, 11.0, 29.0, 20.0),
        (11.0, 2.0, 13.0, 33.0, 23.0),
        (12.0, 2.0, 14.0, 39.0, 28.0),
        (13.0, 2.0, 16.0, 41.0, 29.0),
        (14.0, 2.0, 17.0, 44.0, 30.0),
        (15.0, 2.0, 18.0, 49.0, 35.0),
        (16.0, 2.0, 19.0, 52.0, 36.0),
        (17.0, 2.0, 20.0, 54.0, 38.0),
        (18.0, 2.0, 22.0, 59.0, 42.0),
    ];
    let mut renderer = GpuTerminalRenderer::new_headless(64, 64, font(DEFAULT_LIST))?;
    for (size, dpr, width, height, baseline) in page {
        renderer.set_font(FontConfig {
            size_pt: size,
            dpr,
            ..font(DEFAULT_LIST)
        })?;
        let cell = renderer.cell_metrics();
        assert_eq!(
            (cell.cell_width_px, cell.cell_height_px, cell.baseline_px),
            (width, height, baseline),
            "{size}px at DPR {dpr}"
        );
    }
    Ok(())
}

#[test]
fn gt70_only_the_strings_xterm_joins_become_ligatures() -> TestResult {
    let mut renderer = GpuTerminalRenderer::new_headless(128, 64, font(DEFAULT_LIST))?;
    for text in ["=>", "!=", "</", "|>", "<!--"] {
        assert!(joined(&mut renderer, text)?, "{text} is a ligature");
    }
    for text in ["&&", "www", "++"] {
        assert!(!joined(&mut renderer, text)?, "{text} is separate letters");
    }
    Ok(())
}

#[test]
fn gt70_the_first_family_present_draws_and_the_missing_ones_are_named() -> TestResult {
    let mut renderer = GpuTerminalRenderer::new_headless(128, 64, font(DEFAULT_LIST))?;
    assert!(renderer.missing_families().is_empty());
    let fira = ink(&mut renderer, "gW", CellFlags::empty(), FG)?;

    renderer.set_font(font("'No, Such Font', Absent, fira code, monospace"))?;
    assert_eq!(renderer.missing_families(), ["No, Such Font", "Absent"]);
    assert_eq!(ink(&mut renderer, "gW", CellFlags::empty(), FG)?, fira);

    renderer.set_font(font("Absent"))?;
    assert_eq!(renderer.missing_families(), ["Absent"]);
    Ok(())
}

#[test]
fn gt70_a_family_without_an_italic_face_is_slanted() -> TestResult {
    let mut renderer = GpuTerminalRenderer::new_headless(128, 64, font(DEFAULT_LIST))?;
    let width = usize::try_from(renderer.viewport_px().0)?;
    let slant = |ink: Vec<bool>| -> Option<usize> {
        ink.chunks(width)
            .find_map(|row| row.iter().position(|on| *on))
    };
    let upright = ink(&mut renderer, "||", CellFlags::empty(), NEAR_FG)?;
    let italic = ink(&mut renderer, "||", CellFlags::ITALIC, NEAR_FG)?;
    assert!(slant(italic) > slant(upright));
    Ok(())
}

#[test]
fn gt71_weight_and_letter_spacing_act_as_on_the_page() -> TestResult {
    let mut renderer = GpuTerminalRenderer::new_headless(128, 64, font(DEFAULT_LIST))?;
    let mut drawn = |weight, flags| {
        renderer.set_font(FontConfig {
            weight,
            ..font(DEFAULT_LIST)
        })?;
        ink(&mut renderer, "agW", flags, FG)
    };
    let bold = drawn(400, CellFlags::BOLD)?;
    assert_ne!(
        drawn(300, CellFlags::empty())?,
        drawn(400, CellFlags::empty())?
    );
    assert_eq!(
        drawn(500, CellFlags::empty())?,
        drawn(400, CellFlags::empty())?
    );
    assert_eq!(drawn(600, CellFlags::empty())?, bold);
    assert_eq!(drawn(300, CellFlags::BOLD)?, bold);

    for (spacing, width, left) in [(0.4, 16.0, 0.0), (0.5, 17.0, 0.0), (2.0, 18.0, 1.0)] {
        renderer.set_font(FontConfig {
            letter_spacing: spacing,
            ..font(DEFAULT_LIST)
        })?;
        let cell = renderer.cell_metrics();
        assert_eq!((cell.cell_width_px, cell.glyph_left_px), (width, left));
    }
    Ok(())
}
