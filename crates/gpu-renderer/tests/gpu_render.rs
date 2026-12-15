use std::fs::File;
use std::io::BufWriter;
use std::path::Path;
use std::time::Instant;

use gpu_renderer::{
    CellFlags, CursorState, CursorStyle, FontConfig, FrameSnapshot, GpuTerminalRenderer,
    KittyImage, KittyPlacement, RenderCell, RenderError, RenderRow, Rgba, ThemePalette,
    TurnGutterMark,
};

// The golden PNG is a render artifact for inspection, written under the test
// binary's own target/tmp directory (`CARGO_TARGET_TMPDIR`), so the test runs
// on any machine.
fn golden_png_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("p3-golden.png")
}

fn blank_row(cols: u16, row_idx: u64, theme: &ThemePalette) -> RenderRow {
    RenderRow {
        row_id: [1, row_idx],
        dirty: true,
        cells: vec![RenderCell::blank(theme.fg, theme.bg); usize::from(cols)],
    }
}

fn put_text(
    row: &mut RenderRow,
    start_col: usize,
    text: &str,
    fg: Rgba,
    bg: Rgba,
    flags: CellFlags,
) {
    for (offset, ch) in text.chars().enumerate() {
        let col = start_col.saturating_add(offset);
        if let Some(cell) = row.cells.get_mut(col) {
            *cell = RenderCell::from_char(ch, fg, bg).with_flags(flags);
        }
    }
}

fn put_wide_grapheme(
    row: &mut RenderRow,
    col: usize,
    grapheme: &str,
    fg: Rgba,
    bg: Rgba,
    flags: CellFlags,
) {
    if let Some(cell) = row.cells.get_mut(col) {
        *cell = RenderCell::from_grapheme(grapheme, fg, bg).with_flags(flags | CellFlags::WIDE);
    }
    if let Some(spacer) = row.cells.get_mut(col.saturating_add(1)) {
        *spacer = RenderCell::blank(fg, bg).with_flags(flags | CellFlags::WIDE_SPACER);
    }
}

fn make_kitty_gradient_image(id: u32, width: u32, height: u32) -> KittyImage {
    let mut rgba = Vec::with_capacity((width as usize) * (height as usize) * 4);
    for y in 0..height {
        for x in 0..width {
            let border = x < 3 || y < 3 || x + 3 >= width || y + 3 >= height;
            let stripe = ((x + y) / 12).is_multiple_of(2);
            if border {
                rgba.extend_from_slice(&[245, 210, 90, 255]);
            } else {
                let r = ((x.saturating_mul(255)) / width.max(1)) as u8;
                let g = ((y.saturating_mul(255)) / height.max(1)) as u8;
                let b = if stripe { 220 } else { 140 };
                rgba.extend_from_slice(&[r, g, b, 245]);
            }
        }
    }
    KittyImage {
        id,
        width,
        height,
        rgba,
    }
}

fn make_kitty_underlay_image(id: u32, width: u32, height: u32) -> KittyImage {
    let mut rgba = Vec::with_capacity((width as usize) * (height as usize) * 4);
    for y in 0..height {
        for x in 0..width {
            let check = ((x / 8) + (y / 8)).is_multiple_of(2);
            if check {
                rgba.extend_from_slice(&[54, 88, 128, 255]);
            } else {
                rgba.extend_from_slice(&[38, 62, 92, 255]);
            }
        }
    }
    KittyImage {
        id,
        width,
        height,
        rgba,
    }
}

fn write_png(
    path: &Path,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = File::create(path)?;
    let writer = BufWriter::new(file);
    let mut encoder = png::Encoder::new(writer, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut png_writer = encoder.write_header()?;
    png_writer.write_image_data(rgba)?;
    Ok(())
}

#[derive(Copy, Clone)]
struct PixelRect {
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
}

/// Count how many pixels inside `rect` differ from `bg`,
/// and how many distinct RGB colours appear in that region.
fn region_stats(rgba: &[u8], img_w: u32, img_h: u32, rect: PixelRect, bg: Rgba) -> (usize, usize) {
    let mut non_bg = 0usize;
    let mut colors = std::collections::HashSet::new();
    let x_end = rect.x1.min(img_w);
    let y_end = rect.y1.min(img_h);
    for y in rect.y0.min(y_end)..y_end {
        for x in rect.x0.min(x_end)..x_end {
            let idx = ((y as usize) * (img_w as usize) + (x as usize)) * 4;
            let r = rgba.get(idx).copied().unwrap_or(0);
            let g = rgba.get(idx + 1).copied().unwrap_or(0);
            let b = rgba.get(idx + 2).copied().unwrap_or(0);
            let a = rgba.get(idx + 3).copied().unwrap_or(0);
            colors.insert((r, g, b, a));
            let diff = r.abs_diff(bg.r).max(g.abs_diff(bg.g)).max(b.abs_diff(bg.b));
            if diff > 4 {
                non_bg += 1;
            }
        }
    }
    (non_bg, colors.len())
}

fn cell_rect_px(col0: u16, row0: u16, col1: u16, row1: u16, cell_w: f32, cell_h: f32) -> PixelRect {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let x0 = (f32::from(col0) * cell_w).floor().max(0.0) as u32;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let y0 = (f32::from(row0) * cell_h).floor().max(0.0) as u32;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let x1 = (f32::from(col1) * cell_w).ceil().max(0.0) as u32;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let y1 = (f32::from(row1) * cell_h).ceil().max(0.0) as u32;
    PixelRect { x0, y0, x1, y1 }
}

#[test]
fn golden_80x24_rich_frame_and_png() -> Result<(), Box<dyn std::error::Error>> {
    let cols: u16 = 80;
    let rows: u16 = 24;
    let font = FontConfig {
        family: "Menlo".to_owned(),
        size_pt: 13.0,
        line_height: 1.35,
        letter_spacing: 0.0,
        weight: 400,
        dpr: 2.0,
    };

    let mut renderer = GpuTerminalRenderer::new_headless(800, 600, font)?;
    let metrics = renderer.cell_metrics();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let width_px = (f32::from(cols) * metrics.cell_width_px).round() as u32;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let height_px = (f32::from(rows) * metrics.cell_height_px).round() as u32;
    renderer.resize(width_px, height_px, metrics.dpr)?;

    let theme = ThemePalette::default();
    let mut rows_data: Vec<RenderRow> = (0..rows)
        .map(|r| blank_row(cols, u64::from(r), &theme))
        .collect();

    // Row 0: ANSI + truecolor RGB header
    if let Some(row) = rows_data.get_mut(0) {
        put_text(
            row,
            2,
            "ROUNDUP GPU TERMINAL",
            theme.ansi[4],
            theme.bg,
            CellFlags::BOLD,
        );
        put_text(
            row,
            24,
            "wgpu + cosmic-text + swash",
            theme.ansi[2],
            theme.bg,
            CellFlags::ITALIC,
        );
        // Truecolor RGB gradient word
        let rgb_label = "TRUECOLOR-RGB";
        for (i, ch) in rgb_label.chars().enumerate() {
            let r = (255usize.saturating_sub(i * 18)) as u8;
            let g = (120usize.saturating_add(i * 10)).min(255) as u8;
            let b = (90usize.saturating_add(i * 12)).min(255) as u8;
            if let Some(cell) = row.cells.get_mut(54 + i) {
                *cell = RenderCell::from_char(ch, Rgba::rgb(r, g, b), theme.bg)
                    .with_flags(CellFlags::BOLD);
            }
        }
    }

    // Row 2: Ligatures + styles
    if let Some(row) = rows_data.get_mut(2) {
        put_text(
            row,
            2,
            "Ligatures: fn eq(a, b) => a !== b && a >= 0 -> Ok(())",
            theme.ansi[3],
            theme.bg,
            CellFlags::empty(),
        );
        put_text(row, 58, "DIM TEXT", theme.fg, theme.bg, CellFlags::DIM);
    }

    // Row 4: Wide CJK characters
    if let Some(row) = rows_data.get_mut(4) {
        put_text(row, 2, "CJK:", theme.ansi[6], theme.bg, CellFlags::BOLD);
        let cjk = ["中", "文", "テ", "ス", "ト", "한", "글"];
        for (i, g) in cjk.iter().enumerate() {
            put_wide_grapheme(row, 8 + i * 2, g, theme.fg, theme.bg, CellFlags::empty());
        }
        put_text(
            row,
            24,
            "aligned!",
            theme.ansi[2],
            theme.bg,
            CellFlags::empty(),
        );
    }

    // Row 6: Arabic RTL run (u4649_arabic_runs)
    if let Some(row) = rows_data.get_mut(6) {
        put_text(
            row,
            2,
            "Arabic RTL:",
            theme.ansi[5],
            theme.bg,
            CellFlags::BOLD,
        );
        put_text(
            row,
            15,
            "مرحبا بالعالم",
            theme.ansi[15],
            theme.bg,
            CellFlags::empty(),
        );
    }

    // Row 8: Color emoji (single + ZWJ family sequence)
    if let Some(row) = rows_data.get_mut(8) {
        put_text(row, 2, "Emoji:", theme.ansi[1], theme.bg, CellFlags::BOLD);
        put_wide_grapheme(row, 10, "🚀", theme.fg, theme.bg, CellFlags::empty());
        put_wide_grapheme(row, 13, "👨‍👩‍👧‍👦", theme.fg, theme.bg, CellFlags::empty());
        put_wide_grapheme(row, 16, "✨", theme.fg, theme.bg, CellFlags::empty());
        put_wide_grapheme(row, 19, "🔥", theme.fg, theme.bg, CellFlags::empty());
    }

    // Rows 10..=12: Box drawing + block elements
    if let Some(row) = rows_data.get_mut(10) {
        put_text(
            row,
            2,
            "┌──────────────────────┐",
            theme.ansi[6],
            theme.bg,
            CellFlags::empty(),
        );
    }
    if let Some(row) = rows_data.get_mut(11) {
        put_text(row, 2, "│", theme.ansi[6], theme.bg, CellFlags::empty());
        put_text(row, 4, "░▒▓█", theme.ansi[4], theme.bg, CellFlags::empty());
        put_text(row, 9, "Box + Blocks", theme.fg, theme.bg, CellFlags::BOLD);
        put_text(row, 25, "│", theme.ansi[6], theme.bg, CellFlags::empty());
    }
    if let Some(row) = rows_data.get_mut(12) {
        put_text(
            row,
            2,
            "└──────────────────────┘",
            theme.ansi[6],
            theme.bg,
            CellFlags::empty(),
        );
    }

    // Row 14: Selection + Underlines (solid, double, curly, dotted, dashed) + strikethrough + inverse
    if let Some(row) = rows_data.get_mut(14) {
        put_text(
            row,
            2,
            "SELECTED TEXT",
            theme.fg,
            theme.bg,
            CellFlags::SELECTED,
        );
        put_text(
            row,
            17,
            "Curly",
            theme.fg,
            theme.bg,
            CellFlags::CURLY_UNDERLINE,
        );
        for col in 17..22 {
            if let Some(cell) = row.cells.get_mut(col) {
                cell.underline_color = Some(Rgba::rgb(243, 139, 168));
            }
        }
        put_text(
            row,
            24,
            "Double",
            theme.ansi[4],
            theme.bg,
            CellFlags::DOUBLE_UNDERLINE,
        );
        put_text(
            row,
            32,
            "Strike",
            theme.ansi[1],
            theme.bg,
            CellFlags::STRIKETHROUGH,
        );
        put_text(
            row,
            40,
            "INV",
            theme.ansi[3],
            Rgba::rgb(45, 50, 70),
            CellFlags::INVERSE,
        );
    }

    // Row 16: Cursor over 'C' at col 12 + Kitty z < 0 underlay text at cols 26..42
    if let Some(row) = rows_data.get_mut(16) {
        put_text(
            row,
            2,
            "Prompt $ ",
            theme.ansi[2],
            theme.bg,
            CellFlags::BOLD,
        );
        put_text(row, 11, "echo ok", theme.fg, theme.bg, CellFlags::empty());
    }
    if let Some(row) = rows_data.get_mut(19) {
        put_text(
            row,
            26,
            "Over z<0 img",
            Rgba::rgb(255, 255, 255),
            theme.bg,
            CellFlags::BOLD,
        );
    }

    let kitty_over = make_kitty_gradient_image(1, 160, 120);
    let kitty_under = make_kitty_underlay_image(2, 96, 64);

    let snapshot = FrameSnapshot {
        cols,
        rows,
        dirty: true,
        theme: theme.clone(),
        rows_data,
        cursor: CursorState {
            col: 12,
            row: 16,
            style: CursorStyle::Block,
            visible: true,
            color: theme.cursor,
        },
        images: vec![kitty_over, kitty_under],
        placements: vec![
            KittyPlacement {
                image_id: 1,
                col: 50,
                row: 14,
                cols: 26,
                rows: 8,
                z_index: 1,
                src_rect: None,
            },
            KittyPlacement {
                image_id: 2,
                col: 24,
                row: 18,
                cols: 18,
                rows: 4,
                z_index: -1,
                src_rect: None,
            },
        ],
        gutter_marks: vec![
            TurnGutterMark {
                start_row: 0,
                end_row: 6,
                color: Rgba::rgb(137, 180, 250),
                selected: true,
            },
            TurnGutterMark {
                start_row: 14,
                end_row: 20,
                color: Rgba::rgb(166, 227, 161),
                selected: false,
            },
        ],
    };

    let rgba = renderer.render_to_rgba(&snapshot)?;
    assert_eq!(rgba.len(), (width_px as usize) * (height_px as usize) * 4);

    write_png(&golden_png_path(), width_px, height_px, &rgba)?;

    // Verify every distinct region rendered non-background pixels:
    let regions: &[(&str, PixelRect, usize)] = &[
        (
            "turn_gutter_selected",
            PixelRect {
                x0: 0,
                y0: 0,
                x1: 8,
                y1: (7.0 * metrics.cell_height_px) as u32,
            },
            100,
        ),
        (
            "ansi_and_rgb_header",
            cell_rect_px(2, 0, 68, 1, metrics.cell_width_px, metrics.cell_height_px),
            500,
        ),
        (
            "ligatures_row",
            cell_rect_px(2, 2, 55, 3, metrics.cell_width_px, metrics.cell_height_px),
            400,
        ),
        (
            "cjk_wide_row",
            cell_rect_px(8, 4, 24, 5, metrics.cell_width_px, metrics.cell_height_px),
            300,
        ),
        (
            "arabic_rtl_row",
            cell_rect_px(14, 6, 32, 7, metrics.cell_width_px, metrics.cell_height_px),
            150,
        ),
        (
            "emoji_row",
            cell_rect_px(10, 8, 22, 9, metrics.cell_width_px, metrics.cell_height_px),
            200,
        ),
        (
            "box_drawing_panel",
            cell_rect_px(2, 10, 26, 13, metrics.cell_width_px, metrics.cell_height_px),
            500,
        ),
        (
            "selection_and_underlines",
            cell_rect_px(2, 14, 44, 15, metrics.cell_width_px, metrics.cell_height_px),
            1000,
        ),
        (
            "block_cursor",
            cell_rect_px(
                12,
                16,
                13,
                17,
                metrics.cell_width_px,
                metrics.cell_height_px,
            ),
            100,
        ),
        (
            "kitty_over_image",
            cell_rect_px(
                50,
                14,
                76,
                22,
                metrics.cell_width_px,
                metrics.cell_height_px,
            ),
            5000,
        ),
        (
            "kitty_under_image",
            cell_rect_px(
                24,
                18,
                42,
                22,
                metrics.cell_width_px,
                metrics.cell_height_px,
            ),
            2000,
        ),
    ];

    for &(name, rect, min_non_bg) in regions {
        let (non_bg, distinct) = region_stats(&rgba, width_px, height_px, rect, theme.bg);
        assert!(
            non_bg >= min_non_bg,
            "region `{name}` rendered only {non_bg} non-bg pixels (expected >= {min_non_bg})"
        );
        assert!(
            distinct >= 2,
            "region `{name}` had only {distinct} distinct colors"
        );
    }

    // Verify Kitty image has rich colour diversity (gradient + border)
    let kitty_rect = cell_rect_px(
        50,
        14,
        76,
        22,
        metrics.cell_width_px,
        metrics.cell_height_px,
    );
    let (_, kitty_colors) = region_stats(&rgba, width_px, height_px, kitty_rect, theme.bg);
    assert!(
        kitty_colors > 50,
        "kitty gradient image should contain many distinct colors, got {kitty_colors}"
    );

    // Verify color emoji row rendered multi-colour RGBA bitmaps (not monochrome alpha masks)
    let emoji_rect = cell_rect_px(10, 8, 22, 9, metrics.cell_width_px, metrics.cell_height_px);
    let (_, emoji_colors) = region_stats(&rgba, width_px, height_px, emoji_rect, theme.bg);
    assert!(
        emoji_colors > 30,
        "color emoji row should contain rich RGBA color diversity, got {emoji_colors}"
    );

    let stats = renderer.last_frame_stats();
    assert_eq!(stats.rows_shaped, usize::from(rows));
    assert_eq!(stats.kitty_draws, 2);

    Ok(())
}

#[test]
fn benchmark_120x40_dirty_row_vs_full_frame() -> Result<(), Box<dyn std::error::Error>> {
    let cols: u16 = 120;
    let rows: u16 = 40;
    let font = FontConfig {
        family: "Menlo".to_owned(),
        size_pt: 12.0,
        line_height: 1.3,
        letter_spacing: 0.0,
        weight: 400,
        dpr: 2.0,
    };

    let mut renderer = GpuTerminalRenderer::new_headless(1200, 800, font)?;
    let m = renderer.cell_metrics();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let w = (f32::from(cols) * m.cell_width_px).round() as u32;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let h = (f32::from(rows) * m.cell_height_px).round() as u32;
    renderer.resize(w, h, m.dpr)?;

    let theme = ThemePalette::default();
    let sample_lines = [
        "fn dispatch_rpc(req: &Request) -> Result<Response, RpcError> { // fast path => zero alloc !== slow",
        "    let state = daemon.terminals.get(&req.terminal_id).ok_or(RpcError::NotFound)?;",
        "    if state.cols >= 80 && state.rows >= 24 { state.render_dirty_rows(&palette)?; }",
        "    Ok(Response::accepted(req.seq, state.incarnation)) // 0xdeadbeef 1234567890",
    ];

    let mut rows_data = Vec::with_capacity(usize::from(rows));
    for r in 0..rows {
        let mut row = blank_row(cols, u64::from(r), &theme);
        let line = sample_lines
            .get(usize::from(r) % sample_lines.len())
            .copied()
            .unwrap_or("");
        let fg = theme
            .ansi
            .get(usize::from(r % 7) + 1)
            .copied()
            .unwrap_or(theme.fg);
        put_text(&mut row, 0, line, fg, theme.bg, CellFlags::empty());
        rows_data.push(row);
    }

    let mut snapshot = FrameSnapshot {
        cols,
        rows,
        dirty: true,
        theme: theme.clone(),
        rows_data,
        cursor: CursorState {
            col: 10,
            row: 39,
            style: CursorStyle::Bar,
            visible: true,
            color: theme.cursor,
        },
        images: Vec::new(),
        placements: Vec::new(),
        gutter_marks: vec![TurnGutterMark {
            start_row: 0,
            end_row: 39,
            color: theme.ansi[4],
            selected: true,
        }],
    };

    // Warmup GPU pipelines, Metal shader cache, glyph atlas, and GPU clock frequency.
    for _ in 0..15 {
        renderer.render_to_offscreen(&snapshot)?;
    }
    snapshot.dirty = false;
    for r in &mut snapshot.rows_data {
        r.dirty = false;
    }

    // Measure 40 iterations of single-row dirty incremental render (GPU offscreen)
    let iterations = 40usize;
    let mut single_dirty_ms = Vec::with_capacity(iterations);
    for i in 0..iterations {
        let target_row = i % usize::from(rows);
        if let Some(row) = snapshot.rows_data.get_mut(target_row) {
            row.row_id = [2, (i as u64) + 100];
            row.dirty = true;
            let text =
                format!("frame {i:04}: keystroke latency check => ok !== slow ({target_row:02})");
            put_text(row, 0, &text, theme.ansi[2], theme.bg, CellFlags::empty());
        }

        let t0 = Instant::now();
        renderer.render_to_offscreen(&snapshot)?;
        single_dirty_ms.push(t0.elapsed().as_secs_f64() * 1000.0);

        let stats = renderer.last_frame_stats();
        assert_eq!(stats.rows_shaped, 1);
        assert_eq!(stats.rows_reused, usize::from(rows) - 1);

        if let Some(row) = snapshot.rows_data.get_mut(target_row) {
            row.dirty = false;
        }
    }

    // Measure 20 iterations of full-frame dirty render (GPU offscreen)
    let full_iters = 20usize;
    let mut full_dirty_ms = Vec::with_capacity(full_iters);
    for i in 0..full_iters {
        snapshot.dirty = true;
        for (idx, row) in snapshot.rows_data.iter_mut().enumerate() {
            row.row_id = [3, ((i * 100 + idx) as u64) + 1000];
            row.dirty = true;
        }

        let t0 = Instant::now();
        renderer.render_to_offscreen(&snapshot)?;
        full_dirty_ms.push(t0.elapsed().as_secs_f64() * 1000.0);

        let stats = renderer.last_frame_stats();
        assert_eq!(stats.rows_shaped, usize::from(rows));
        assert_eq!(stats.rows_reused, 0);
    }

    single_dirty_ms.sort_by(f64::total_cmp);
    full_dirty_ms.sort_by(f64::total_cmp);

    let s_med = percentile(&single_dirty_ms, 0.50);
    let s_p95 = percentile(&single_dirty_ms, 0.95);
    let f_med = percentile(&full_dirty_ms, 0.50);
    let f_p95 = percentile(&full_dirty_ms, 0.95);

    println!(
        "120x40 GPU frame bench ({w}x{h}px @ 2x DPR) | single-row dirty: median={s_med:.3} ms p95={s_p95:.3} ms | full-frame dirty: median={f_med:.3} ms p95={f_p95:.3} ms"
    );

    #[cfg(not(debug_assertions))]
    {
        assert!(
            s_med < 2.0,
            "release single-row dirty median {s_med:.3} ms exceeded 2.0 ms target"
        );
    }

    Ok(())
}

#[test]
fn cell_metrics_retina_dpr_and_resize() -> Result<(), Box<dyn std::error::Error>> {
    let font_1x = FontConfig {
        family: "Menlo".to_owned(),
        size_pt: 14.0,
        line_height: 1.3,
        letter_spacing: 0.0,
        weight: 400,
        dpr: 1.0,
    };
    let mut renderer = GpuTerminalRenderer::new_headless(800, 600, font_1x)?;
    let m1 = renderer.cell_metrics();
    assert!(m1.cell_width_px >= 5.0);
    assert!(m1.cell_height_px >= 12.0);
    assert!(m1.baseline_px > 0.0 && m1.baseline_px <= m1.cell_height_px);

    renderer.resize(1600, 1200, 2.0)?;
    let m2 = renderer.cell_metrics();
    assert_eq!(renderer.viewport_px(), (1600, 1200));
    assert!(
        m2.cell_width_px > m1.cell_width_px * 1.5,
        "2x DPR cell_width ({}) should scale vs 1x ({})",
        m2.cell_width_px,
        m1.cell_width_px
    );
    assert!(
        m2.cell_height_px > m1.cell_height_px * 1.5,
        "2x DPR cell_height ({}) should scale vs 1x ({})",
        m2.cell_height_px,
        m1.cell_height_px
    );

    let (cols, rows) = renderer.grid_size();
    assert!(cols >= 40 && rows >= 20);

    // Invalid dimensions & font rejected without panic
    assert!(matches!(
        renderer.resize(0, 600, 2.0),
        Err(RenderError::InvalidDimensions { .. })
    ));
    assert!(matches!(
        renderer.resize(800, 600, f32::NAN),
        Err(RenderError::InvalidDimensions { .. })
    ));
    assert!(matches!(
        renderer.set_font(FontConfig {
            size_pt: 0.0,
            ..FontConfig::default()
        }),
        Err(RenderError::InvalidFont { .. })
    ));

    Ok(())
}

#[test]
fn dirty_row_cache_invalidation_rules() -> Result<(), Box<dyn std::error::Error>> {
    let cols: u16 = 40;
    let rows: u16 = 6;
    let mut renderer = GpuTerminalRenderer::new_headless(640, 320, FontConfig::default())?;
    let mut theme = ThemePalette::default();

    let mut rows_data: Vec<RenderRow> = (0..rows)
        .map(|r| {
            let mut row = blank_row(cols, u64::from(r), &theme);
            put_text(
                &mut row,
                0,
                "hello cache",
                theme.fg,
                theme.bg,
                CellFlags::empty(),
            );
            row
        })
        .collect();

    let mut snapshot = FrameSnapshot {
        cols,
        rows,
        dirty: false,
        theme: theme.clone(),
        rows_data: rows_data.clone(),
        cursor: CursorState::default(),
        images: Vec::new(),
        placements: Vec::new(),
        gutter_marks: Vec::new(),
    };

    // Frame 1: cold cache -> all 6 rows shaped
    renderer.render_to_offscreen(&snapshot)?;
    assert_eq!(renderer.last_frame_stats().rows_shaped, 6);

    // Frame 2: nothing dirty, same row_ids -> 0 rows shaped, 6 reused
    for r in &mut snapshot.rows_data {
        r.dirty = false;
    }
    renderer.render_to_offscreen(&snapshot)?;
    assert_eq!(renderer.last_frame_stats().rows_shaped, 0);
    assert_eq!(renderer.last_frame_stats().rows_reused, 6);

    // Frame 3: change row_id on row 2 even with dirty=false -> shapes only row 2
    if let Some(r) = snapshot.rows_data.get_mut(2) {
        r.row_id = [99, 2];
    }
    renderer.render_to_offscreen(&snapshot)?;
    assert_eq!(renderer.last_frame_stats().rows_shaped, 1);
    assert_eq!(renderer.last_frame_stats().rows_reused, 5);

    // Frame 4: theme change -> invalidates and reshapes all 6 rows
    theme.bg = Rgba::rgb(10, 12, 18);
    snapshot.theme = theme.clone();
    renderer.render_to_offscreen(&snapshot)?;
    assert_eq!(renderer.last_frame_stats().rows_shaped, 6);

    // Frame 5: font change -> invalidates and reshapes all 6 rows
    renderer.set_font(FontConfig {
        size_pt: 15.0,
        ..FontConfig::default()
    })?;
    rows_data.iter_mut().for_each(|r| r.dirty = false);
    snapshot.rows_data = rows_data;
    renderer.render_to_offscreen(&snapshot)?;
    assert_eq!(renderer.last_frame_stats().rows_shaped, 6);

    Ok(())
}

#[test]
fn empty_frame_cursor_styles_and_headless_surface_error() -> Result<(), Box<dyn std::error::Error>>
{
    let mut renderer = GpuTerminalRenderer::new_headless(320, 160, FontConfig::default())?;
    let theme = ThemePalette::default();

    let mut empty = FrameSnapshot {
        cols: 20,
        rows: 5,
        dirty: true,
        theme: theme.clone(),
        rows_data: Vec::new(),
        cursor: CursorState {
            col: 2,
            row: 1,
            style: CursorStyle::Block,
            visible: false,
            color: theme.cursor,
        },
        images: Vec::new(),
        placements: Vec::new(),
        gutter_marks: Vec::new(),
    };

    // Headless render_to_surface returns RenderError::NoSurface
    assert!(matches!(
        renderer.render_to_surface(&empty),
        Err(RenderError::NoSurface)
    ));

    // Empty invisible-cursor frame equals solid theme.bg everywhere
    let blank_pixels = renderer.render_to_rgba(&empty)?;
    let full_rect = PixelRect {
        x0: 0,
        y0: 0,
        x1: 320,
        y1: 160,
    };
    let (non_bg, _) = region_stats(&blank_pixels, 320, 160, full_rect, theme.bg);
    assert_eq!(non_bg, 0);

    // Every visible cursor style renders pixels inside the cursor cell
    let m = renderer.cell_metrics();
    let cursor_rect = cell_rect_px(2, 1, 3, 2, m.cell_width_px, m.cell_height_px);
    for style in [
        CursorStyle::Block,
        CursorStyle::Bar,
        CursorStyle::Underline,
        CursorStyle::Hollow,
    ] {
        empty.cursor.visible = true;
        empty.cursor.style = style;
        let pixels = renderer.render_to_rgba(&empty)?;
        let (non_bg, _) = region_stats(&pixels, 320, 160, cursor_rect, theme.bg);
        assert!(
            non_bg > 10,
            "cursor style {style:?} produced only {non_bg} pixels"
        );
    }

    Ok(())
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted.get(idx).copied().unwrap_or(0.0)
}
