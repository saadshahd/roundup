use std::error::Error;
use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

use crate::atlas::GlyphAtlas;
use crate::kitty::KittyManager;
use crate::row_paint::{emit_cursor_rect, emit_turn_gutter_marks};
use crate::shaper::{CachedRow, RowShaper};
use crate::{
    CellFlags, CellMetrics, CursorState, CursorStyle, FontConfig, FrameSnapshot,
    GpuTerminalRenderer, KittyImage, KittyPlacement, RenderCell, RenderRow, Rgba, ThemePalette,
    TurnGutterMark,
};

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let waker = Waker::noop();
    let mut cx = Context::from_waker(waker);
    loop {
        if let Poll::Ready(out) = future.as_mut().poll(&mut cx) {
            return out;
        }
        std::thread::yield_now();
    }
}

fn headless_device() -> Result<(wgpu::Device, wgpu::Queue), Box<dyn Error>> {
    let instance = wgpu::Instance::default();
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        compatible_surface: None,
        force_fallback_adapter: false,
        apply_limit_buckets: false,
    }))
    .or_else(|_| {
        block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: true,
            apply_limit_buckets: false,
        }))
    })?;

    let pair = block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))?;
    Ok(pair)
}

fn atlas_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("test.atlas_bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

fn kitty_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("test.kitty_bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

fn sample_metrics(dpr: f32) -> CellMetrics {
    CellMetrics {
        cell_width_px: 10.0 * dpr,
        cell_height_px: 20.0 * dpr,
        baseline_px: 15.0 * dpr,
        underline_offset_px: 17.0 * dpr,
        underline_thickness_px: 1.0 * dpr,
        strikethrough_offset_px: 10.0 * dpr,
        dpr,
    }
}

#[test]
fn gt2_row_paint_emits_turn_gutter_marks_and_cursor_rects() {
    let metrics = sample_metrics(2.0);
    let mut gutter = Vec::new();
    let marks = [
        TurnGutterMark {
            start_row: 0,
            end_row: 2,
            color: Rgba::new(100, 160, 255, 255),
            selected: false,
        },
        TurnGutterMark {
            start_row: 4,
            end_row: 12,
            color: Rgba::new(255, 180, 80, 255),
            selected: true,
        },
        TurnGutterMark {
            start_row: 20,
            end_row: 22,
            color: Rgba::WHITE,
            selected: false,
        },
    ];
    emit_turn_gutter_marks(&marks, 8, metrics, &mut gutter);
    assert_eq!(gutter.len(), 2);
    assert_eq!(gutter.first().map(|r| r[2]), Some(4.0));
    assert_eq!(
        gutter.first().map(|r| r[3]),
        Some(3.0 * metrics.cell_height_px)
    );
    assert_eq!(gutter.get(1).map(|r| r[2]), Some(6.0));
    assert_eq!(
        gutter.get(1).map(|r| r[3]),
        Some(4.0 * metrics.cell_height_px)
    );

    let mut cursors = Vec::new();
    for style in [
        CursorStyle::Block,
        CursorStyle::Bar,
        CursorStyle::Underline,
        CursorStyle::Hollow,
    ] {
        emit_cursor_rect(
            CursorState {
                col: 2,
                row: 1,
                style,
                visible: true,
                color: Rgba::WHITE,
            },
            80,
            24,
            metrics,
            &mut cursors,
        );
    }
    emit_cursor_rect(
        CursorState {
            col: 2,
            row: 1,
            style: CursorStyle::Block,
            visible: false,
            color: Rgba::WHITE,
        },
        80,
        24,
        metrics,
        &mut cursors,
    );
    assert_eq!(cursors.len(), 4);
    assert_eq!(cursors.first().map(|r| r[2]), Some(metrics.cell_width_px));
    assert_eq!(cursors.get(1).map(|r| r[2]), Some(4.0));
    assert_eq!(cursors.get(2).map(|r| r[3]), Some(4.0));
    assert!(cursors.get(3).is_some_and(|r| r[8] > 0.0));
}

#[test]
fn gt2_shaper_metrics_font_and_dpr_scaling() -> Result<(), Box<dyn Error>> {
    let font = FontConfig {
        family: "Menlo".to_owned(),
        size_pt: 13.0,
        line_height: 1.3,
        letter_spacing: 0.0,
        weight: 400,
        dpr: 1.0,
    };
    let mut shaper = RowShaper::new(font.clone())?;
    let m1 = shaper.metrics();
    assert!(m1.cell_width_px > 0.0 && m1.cell_height_px > 0.0);
    assert!((shaper.font_config().dpr - 1.0).abs() < f32::EPSILON);

    shaper.set_dpr(2.0)?;
    let m2 = shaper.metrics();
    assert!(m2.cell_width_px > m1.cell_width_px);
    assert!(m2.cell_height_px > m1.cell_height_px);
    assert!(shaper.set_dpr(0.0).is_err());

    let mut larger = font;
    larger.size_pt = 16.0;
    larger.dpr = 2.0;
    shaper.set_font(larger)?;
    assert!((shaper.font_config().size_pt - 16.0).abs() < f32::EPSILON);
    Ok(())
}

#[test]
fn gt2_shaper_and_atlas_shape_ligatures_bidi_cjk_emoji_and_box_drawing()
-> Result<(), Box<dyn Error>> {
    let (device, queue) = headless_device()?;
    let mut atlas = GlyphAtlas::new(&device, atlas_layout(&device));
    let _ = atlas.bind_group();
    assert!(atlas.alpha_size() > 0.0);
    assert!(atlas.color_size() > 0.0);
    assert_eq!(atlas.generation(), 1);

    let mut shaper = RowShaper::new(FontConfig::default())?;
    let theme = ThemePalette::default();
    let accent_bg = Rgba::new(40, 60, 90, 255);

    let mut cells = vec![RenderCell::blank(theme.fg, theme.bg); 48];
    for (idx, ch) in "fn=>!=مرحبا┌─┐".chars().enumerate() {
        if let Some(slot) = cells.get_mut(idx) {
            *slot = RenderCell::from_char(ch, theme.fg, accent_bg);
        }
    }
    if let Some(slot) = cells.get_mut(20) {
        *slot = RenderCell::from_grapheme("漢", theme.fg, theme.bg).with_flags(CellFlags::WIDE);
    }
    if let Some(slot) = cells.get_mut(21) {
        *slot = RenderCell::blank(theme.fg, theme.bg).with_flags(CellFlags::WIDE_SPACER);
    }
    if let Some(slot) = cells.get_mut(22) {
        *slot = RenderCell::from_grapheme("🚀", theme.fg, theme.bg).with_flags(CellFlags::WIDE);
    }
    if let Some(slot) = cells.get_mut(23) {
        *slot = RenderCell::blank(theme.fg, theme.bg).with_flags(CellFlags::WIDE_SPACER);
    }

    let row = RenderRow {
        row_id: [1, 0],
        dirty: true,
        cells: cells.into(),
    };
    let mut cached = CachedRow::default();
    shaper.shape_row(
        0,
        48,
        &row,
        &theme,
        &device,
        &queue,
        &mut atlas,
        &mut cached,
    )?;

    assert!(!cached.bg_rects.is_empty());
    assert!(!cached.fg_rects.is_empty());
    assert!(!cached.glyphs.is_empty());
    Ok(())
}

#[test]
fn gt2_shaper_finishes_rows_of_every_box_drawing_char() {
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let outcome = (|| -> Result<CachedRow, String> {
            let (device, queue) = headless_device().map_err(|e| e.to_string())?;
            let mut atlas = GlyphAtlas::new(&device, atlas_layout(&device));
            let mut shaper = RowShaper::new(FontConfig::default()).map_err(|e| e.to_string())?;
            let theme = ThemePalette::default();
            let cells: Vec<RenderCell> = ('\u{2500}'..='\u{259F}')
                .map(|ch| RenderCell::from_char(ch, theme.fg, theme.bg))
                .collect();
            let cols = u16::try_from(cells.len()).map_err(|e| e.to_string())?;
            let row = RenderRow {
                row_id: [1, 0],
                dirty: true,
                cells: cells.into(),
            };
            let mut cached = CachedRow::default();
            shaper
                .shape_row(
                    0,
                    cols,
                    &row,
                    &theme,
                    &device,
                    &queue,
                    &mut atlas,
                    &mut cached,
                )
                .map_err(|e| e.to_string())?;
            Ok(cached)
        })();
        let _ = done_tx.send(outcome);
    });
    let cached = done_rx
        .recv_timeout(std::time::Duration::from_secs(20))
        .expect("shape_row never returned for a row of box-drawing chars")
        .expect("shape_row failed");
    assert!(!cached.fg_rects.is_empty());
    assert!(!cached.glyphs.is_empty());
}

#[test]
fn gt2_kitty_manager_prepares_under_and_over_placements() -> Result<(), Box<dyn Error>> {
    let (device, queue) = headless_device()?;
    let mut manager = KittyManager::new(&device, kitty_layout(&device));
    let metrics = sample_metrics(2.0);
    let images = [
        KittyImage {
            id: 1,
            width: 2,
            height: 2,
            rgba: vec![255; 16],
        },
        KittyImage {
            id: 2,
            width: 2,
            height: 2,
            rgba: vec![128; 16],
        },
    ];
    let placements = [
        KittyPlacement {
            image_id: 1,
            col: 0,
            row: 0,
            cols: 4,
            rows: 2,
            src_rect: None,
            z_index: -1,
        },
        KittyPlacement {
            image_id: 2,
            col: 5,
            row: 1,
            cols: 3,
            rows: 2,
            src_rect: None,
            z_index: 2,
        },
    ];

    manager.prepare(&device, &queue, &images, &placements, metrics);
    assert_eq!(manager.total_draws(), 2);
    assert_eq!(manager.instances().len(), 2);
    assert_eq!(manager.under_draws().len(), 1);
    assert_eq!(manager.over_draws().len(), 1);
    assert!(manager.bind_group(1).is_some());
    assert!(manager.bind_group(2).is_some());

    manager.prepare(&device, &queue, &images[..1], &placements[..1], metrics);
    assert_eq!(manager.total_draws(), 1);
    assert!(manager.bind_group(1).is_some());
    assert!(manager.bind_group(2).is_none());
    Ok(())
}

fn make_text_row(id: u64, text: &str, cols: usize, theme: &ThemePalette, dirty: bool) -> RenderRow {
    let mut cells = vec![RenderCell::blank(theme.fg, theme.bg); cols];
    let accent_bg = Rgba::new(35, 50, 75, 255);
    for (idx, ch) in text.chars().take(cols).enumerate() {
        if let Some(slot) = cells.get_mut(idx) {
            let mut cell = RenderCell::from_char(ch, theme.fg, accent_bg);
            if idx % 7 == 0 {
                cell.flags.insert(CellFlags::UNDERLINE);
            }
            *slot = cell;
        }
    }
    RenderRow {
        row_id: [0, id],
        dirty,
        cells: cells.into(),
    }
}

#[test]
fn gt11_gt19_scroll_shift_reuses_cached_rows_and_matches_fresh_rgba() -> Result<(), Box<dyn Error>>
{
    let theme = ThemePalette::default();
    let mut renderer = match GpuTerminalRenderer::new_headless(640, 320, FontConfig::default()) {
        Ok(renderer) => renderer,
        Err(crate::RenderError::AdapterUnavailable(_)) => return Ok(()),
        Err(error) => return Err(Box::new(error)),
    };
    let mut fresh_renderer = GpuTerminalRenderer::new_headless(640, 320, FontConfig::default())?;

    let cols = 40u16;
    let rows = 12u16;
    let initial_rows: Vec<RenderRow> = (10..22)
        .map(|id| {
            make_text_row(
                id,
                &format!("row-{id:03} │ fn=>!= ok"),
                usize::from(cols),
                &theme,
                true,
            )
        })
        .collect();
    let initial = FrameSnapshot {
        cols,
        rows,
        dirty: true,
        theme: theme.clone(),
        rows_data: initial_rows,
        cursor: CursorState::default(),
        images: Vec::new(),
        placements: Vec::new(),
        gutter_marks: Vec::new(),
    };
    let _ = renderer.render_to_rgba(&initial)?;

    let mut scrolled_rows = vec![make_text_row(
        9,
        "row-009 │ fn=>!= ok",
        usize::from(cols),
        &theme,
        true,
    )];
    for id in 10..21 {
        scrolled_rows.push(make_text_row(
            id,
            &format!("row-{id:03} │ fn=>!= ok"),
            usize::from(cols),
            &theme,
            false,
        ));
    }
    let scrolled = FrameSnapshot {
        cols,
        rows,
        dirty: false,
        theme,
        rows_data: scrolled_rows,
        cursor: CursorState::default(),
        images: Vec::new(),
        placements: Vec::new(),
        gutter_marks: Vec::new(),
    };

    let cached_rgba = renderer.render_to_rgba(&scrolled)?;
    let stats = renderer.last_frame_stats();
    assert_eq!(
        stats.rows_shaped, 1,
        "only newly exposed row shapes: {stats:?}"
    );
    assert_eq!(
        stats.rows_reused, 11,
        "all 11 shifted rows reuse cache: {stats:?}"
    );

    let fresh_rgba = fresh_renderer.render_to_rgba(&scrolled)?;
    assert_eq!(
        cached_rgba, fresh_rgba,
        "shifted cached rows must render bit-for-bit identically to a fresh render"
    );
    Ok(())
}

#[test]
fn gt2_a_cell_the_engine_calls_narrow_stays_in_its_neighbours_run() -> Result<(), Box<dyn Error>> {
    let (device, queue) = headless_device()?;
    let mut atlas = GlyphAtlas::new(&device, atlas_layout(&device));
    let mut shaper = RowShaper::new(FontConfig::default())?;
    let theme = ThemePalette::default();
    for narrow in ['\u{1F321}', '\u{3099}', '\u{303F}'] {
        let mut cells = vec![RenderCell::blank(theme.fg, theme.bg); 8];
        for (slot, ch) in cells.iter_mut().zip(['a', narrow, 'b']) {
            *slot = RenderCell::from_char(ch, theme.fg, theme.bg);
        }
        let row = RenderRow {
            row_id: [2, 0],
            dirty: true,
            cells: cells.into(),
        };
        shaper.shape_row(
            0,
            8,
            &row,
            &theme,
            &device,
            &queue,
            &mut atlas,
            &mut CachedRow::default(),
        )?;
        assert!(shaper.has_cached_run(&format!("a{narrow}b")), "{narrow:?}");
    }
    Ok(())
}

/// DOD bench: `cargo test -p gpu-renderer --release dod_bench_ -- --ignored --nocapture`.
#[test]
#[ignore = "timing bench, run by hand"]
fn dod_bench_shape_row_non_ascii_runs() -> Result<(), Box<dyn Error>> {
    let (device, queue) = headless_device()?;
    let mut atlas = GlyphAtlas::new(&device, atlas_layout(&device));
    let mut shaper = RowShaper::new(FontConfig::default())?;
    let theme = ThemePalette::default();
    let texts = [
        "fn main() { println!(\"héllo wörld — ünïcode ✓\"); }",
        "┌──────────────┐ │ 漢字かな交じり文 │ └──────────────┘",
        "git status → modified: src/lib.rs · café résumé naïve",
    ];
    let rows: Vec<RenderRow> = texts
        .iter()
        .enumerate()
        .map(|(i, t)| make_text_row(i as u64 + 1, t, 80, &theme, true))
        .collect();
    let mut cached = CachedRow::default();
    for row in &rows {
        shaper.shape_row(0, 80, row, &theme, &device, &queue, &mut atlas, &mut cached)?;
    }
    let iterations = 20_000usize;
    let start = std::time::Instant::now();
    for i in 0..iterations {
        let row = &rows[i % rows.len()];
        shaper.shape_row(0, 80, row, &theme, &device, &queue, &mut atlas, &mut cached)?;
    }
    let elapsed = start.elapsed();
    println!(
        "dod_bench shape_row non-ascii: {:.0} ns/row over {iterations} rows",
        elapsed.as_nanos() as f64 / iterations as f64
    );
    Ok(())
}
