use std::sync::Mutex;
use std::time::Instant;

use ghostty_vt::ScrollViewport;
use gpu_renderer::{CellMetrics, FontConfig, FrameSnapshot, GpuTerminalRenderer, SharedGpu};
use gpu_terminal_host::contract::{TerminalBackend, TurnRow};

use crate::EngineError;
use crate::frame_bridge::FrameBridge;
use crate::manager::GpuTerminalManager;
use crate::session::GpuTerminalSession;

const DEFAULT_PADDING_LEFT_CSS: f32 = 6.0;
const DEFAULT_PADDING_TOP_CSS: f32 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenshotScope {
    Viewport,
    AtScrollRow { top_row: usize },
    Turn { turn_index: usize },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenshotOptions {
    pub scope: ScreenshotScope,
    pub dpr: f32,
    pub max_height_px: Option<u32>,
    pub include_gutter: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenshotResult {
    pub png_bytes: Vec<u8>,
    pub width_px: u32,
    pub height_px: u32,
    pub cols: u16,
    pub rows: u16,
    pub render_us: u64,
}

#[derive(Clone, Debug, PartialEq)]
struct CaptureKey {
    font: FontConfig,
}

struct SharedCapture {
    renderer: GpuTerminalRenderer,
    key: CaptureKey,
    capture_bridges: CaptureBridges,
}

#[derive(Default)]
struct CaptureBridges {
    terminal: Option<String>,
    bridge: Option<FrameBridge>,
}

static SHARED_CAPTURE: Mutex<Option<Result<SharedCapture, String>>> = Mutex::new(None);

impl GpuTerminalManager {
    pub fn screenshot_png(
        &self,
        terminal_id: &str,
        opts: &ScreenshotOptions,
    ) -> Result<ScreenshotResult, EngineError> {
        let started = Instant::now();
        let handle = self
            .get(terminal_id)
            .ok_or_else(|| EngineError::NotFound(terminal_id.to_owned()))?;
        let dpr = sanitize_dpr(opts.dpr);
        let font = capture_font(handle.session().font(), dpr);

        let mut result = with_shared_capture(&self.gpu, &font, |shared| {
            let metrics = shared.renderer.cell_metrics();
            let frames = capture_frames(
                terminal_id,
                &mut handle.session(),
                &mut shared.capture_bridges,
                metrics,
                opts,
            )?;
            paint_tiles(&mut shared.renderer, &frames, dpr)
        })?;

        result.render_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
        Ok(result)
    }
}

struct CapturePlan {
    top_row: usize,
    rows_captured: usize,
    restore_viewport: bool,
}

fn resolve_scope(
    backend: &crate::backend::GhosttyBackend,
    scope: ScreenshotScope,
    max_height_px: Option<u32>,
    metrics: CellMetrics,
) -> Result<CapturePlan, EngineError> {
    let grid_rows = backend.screen().rows();
    let total = backend.terminal().total_rows().unwrap_or(0);
    if total == 0 || grid_rows == 0 {
        return Err(EngineError::NotFound(format!(
            "terminal has no rows to capture (total={total})"
        )));
    }
    let row_cap = max_rows_for_height(max_height_px, metrics);

    match scope {
        ScreenshotScope::Viewport => Ok(CapturePlan {
            top_row: backend.screen().viewport_y(),
            rows_captured: grid_rows,
            restore_viewport: false,
        }),
        ScreenshotScope::AtScrollRow { top_row } => Ok(CapturePlan {
            top_row: clamp_top(top_row, grid_rows, total),
            rows_captured: grid_rows,
            restore_viewport: true,
        }),
        ScreenshotScope::Turn { turn_index } => {
            let turn = turn_span(backend, turn_index)?;
            let span = turn.last.saturating_sub(turn.first).saturating_add(1);
            Ok(CapturePlan {
                top_row: turn.first,
                rows_captured: row_cap.map_or(span, |cap| span.min(cap)).max(1).min(total),
                restore_viewport: true,
            })
        }
    }
}

fn clamp_top(top_row: usize, grid_rows: usize, total: usize) -> usize {
    top_row.min(total.saturating_sub(grid_rows))
}

fn turn_span(
    backend: &crate::backend::GhosttyBackend,
    turn_index: usize,
) -> Result<TurnRow, EngineError> {
    backend
        .turns()
        .get(turn_index)
        .cloned()
        .ok_or_else(|| EngineError::NotFound(format!("turn index {turn_index} out of range")))
}

fn max_rows_for_height(max_height_px: Option<u32>, metrics: CellMetrics) -> Option<usize> {
    let max_height_px = max_height_px?;
    #[allow(clippy::cast_precision_loss)]
    let usable = max_height_px as f32 - 2.0 * DEFAULT_PADDING_TOP_CSS * metrics.dpr;
    if usable <= 0.0 {
        return Some(1);
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let rows = (usable / metrics.cell_height_px.max(1.0)).floor() as usize;
    Some(rows.max(1))
}

fn capture_font(base: &FontConfig, dpr: f32) -> FontConfig {
    let mut font = base.clone();
    font.dpr = dpr;
    font
}

fn sanitize_dpr(dpr: f32) -> f32 {
    if dpr.is_finite() && dpr > 0.0 {
        dpr.clamp(0.5, 8.0)
    } else {
        2.0
    }
}

fn with_shared_capture<R>(
    gpu: &SharedGpu,
    font: &FontConfig,
    f: impl FnOnce(&mut SharedCapture) -> Result<R, EngineError>,
) -> Result<R, EngineError> {
    let mut slot = SHARED_CAPTURE
        .lock()
        .map_err(|e| EngineError::LockPoisoned(e.to_string()))?;
    if let Some(Ok(shared)) = &*slot
        && !shared.renderer.draws_with(gpu)
    {
        *slot = None;
    }
    if slot.is_none() {
        match GpuTerminalRenderer::new_shared(gpu, 1, 1, font.clone()) {
            Ok(renderer) => {
                *slot = Some(Ok(SharedCapture {
                    renderer,
                    key: CaptureKey { font: font.clone() },
                    capture_bridges: CaptureBridges::default(),
                }));
            }
            Err(e) => {
                let message = e.to_string();
                *slot = Some(Err(message.clone()));
                return Err(EngineError::Render(
                    gpu_renderer::RenderError::DeviceCreation(message),
                ));
            }
        }
    }
    let shared = match slot.as_mut() {
        Some(Ok(shared)) => shared,
        Some(Err(message)) => {
            return Err(EngineError::Render(
                gpu_renderer::RenderError::DeviceCreation(message.clone()),
            ));
        }
        None => {
            return Err(EngineError::Render(
                gpu_renderer::RenderError::DeviceCreation("unreachable slot".to_owned()),
            ));
        }
    };
    if shared.key.font != *font {
        shared.renderer.set_font(font.clone())?;
        shared.key = CaptureKey { font: font.clone() };
        shared.capture_bridges = CaptureBridges::default();
    }
    f(shared)
}

struct CapturedTile {
    snapshot: FrameSnapshot,
    tile_rows: usize,
    wanted_top: usize,
    scroll_top: usize,
}

struct CapturedFrames {
    cols: u16,
    grid_rows: usize,
    capture_rows: usize,
    tiles: Vec<CapturedTile>,
}

fn capture_frames(
    terminal_id: &str,
    session: &mut GpuTerminalSession,
    capture_bridges: &mut CaptureBridges,
    metrics: CellMetrics,
    opts: &ScreenshotOptions,
) -> Result<CapturedFrames, EngineError> {
    let saved_viewport = session.backend().screen().viewport_y();
    let plan = resolve_scope(session.backend(), opts.scope, opts.max_height_px, metrics)?;
    let backend = session.backend();
    let cols = u16::try_from(backend.screen().cols()).unwrap_or(u16::MAX);
    let grid_rows = backend.screen().rows();
    let total = backend.terminal().total_rows().unwrap_or(0);
    let capture_rows = plan.rows_captured.min(total);

    if capture_bridges.terminal.as_deref() != Some(terminal_id) {
        *capture_bridges = CaptureBridges {
            terminal: Some(terminal_id.to_owned()),
            bridge: Some(FrameBridge::new()?),
        };
    }
    let bridge = capture_bridges
        .bridge
        .as_mut()
        .ok_or_else(|| EngineError::Encode("missing capture bridge".to_owned()))?;

    let mut tiles = Vec::new();
    let mut produced = 0usize;
    while produced < capture_rows {
        let tile_rows = grid_rows.min(capture_rows.saturating_sub(produced));
        let wanted_top = plan
            .top_row
            .saturating_add(produced)
            .min(total.saturating_sub(1));
        let scroll_top = clamp_top(wanted_top, grid_rows, total);
        session
            .backend_mut()
            .terminal_mut()
            .scroll_viewport(ScrollViewport::Row(scroll_top))
            .map_err(EngineError::Vt)?;

        let snapshot = if opts.include_gutter {
            session.backend_mut().frame_with_gutter(bridge)?
        } else {
            session.backend_mut().frame_with(bridge)?
        };
        tiles.push(CapturedTile {
            snapshot,
            tile_rows,
            wanted_top,
            scroll_top,
        });
        produced = produced.saturating_add(tile_rows);
    }

    if plan.restore_viewport {
        session
            .backend_mut()
            .terminal_mut()
            .scroll_viewport(ScrollViewport::Row(saved_viewport))
            .map_err(EngineError::Vt)?;
    }
    let _ = session.backend_mut().drain_events();

    Ok(CapturedFrames {
        cols,
        grid_rows,
        capture_rows,
        tiles,
    })
}

fn paint_tiles(
    renderer: &mut GpuTerminalRenderer,
    frames: &CapturedFrames,
    dpr: f32,
) -> Result<ScreenshotResult, EngineError> {
    let CapturedFrames {
        cols,
        grid_rows,
        capture_rows,
        ref tiles,
    } = *frames;
    let metrics = renderer.cell_metrics();

    let pad_left_px = DEFAULT_PADDING_LEFT_CSS * dpr;
    let pad_top_px = DEFAULT_PADDING_TOP_CSS * dpr;

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let width_px = (f32::from(cols.max(2)) * metrics.cell_width_px + pad_left_px * 2.0)
        .ceil()
        .max(1.0) as u32;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let tile_height_px = ((grid_rows.min(usize::from(u16::MAX)) as f32) * metrics.cell_height_px
        + pad_top_px * 2.0)
        .ceil()
        .max(1.0) as u32;
    renderer.resize(width_px, tile_height_px, dpr)?;

    let cell_h = metrics.cell_height_px.max(1.0);
    let mut out: Vec<u8> = Vec::new();
    let mut out_height = 0usize;
    let mut out_width = 0u32;

    for tile in tiles {
        let rgba = renderer.render_to_rgba(&tile.snapshot)?;
        let (rw, rh) = renderer.viewport_px();
        out_width = out_width.max(rw);

        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let stride = (rw as usize).saturating_mul(4);
        if stride == 0 {
            return Err(EngineError::Encode("zero-width capture".to_owned()));
        }
        for captured_idx in 0..tile.tile_rows {
            let viewport_row = tile
                .wanted_top
                .saturating_add(captured_idx)
                .saturating_sub(tile.scroll_top);
            if viewport_row >= grid_rows {
                continue;
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let (src_start, src_end) = {
                let row_f = viewport_row.min(usize::from(u16::MAX)) as f32;
                let start = (pad_top_px + row_f * cell_h).round().max(0.0) as usize;
                let end = (pad_top_px + (row_f + 1.0) * cell_h).round().max(0.0) as usize;
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let rh_us = rh as usize;
                (start.min(rh_us), end.min(rh_us))
            };
            if src_start >= src_end {
                continue;
            }
            for y in src_start..src_end {
                let row_start = y.saturating_mul(stride);
                if let Some(band) = rgba.get(row_start..row_start.saturating_add(stride)) {
                    out.extend_from_slice(band);
                }
            }
            out_height += src_end - src_start;
        }
    }

    if out.is_empty() {
        return Err(EngineError::Encode("empty capture".to_owned()));
    }
    let pixels = out.as_chunks::<4>().0;
    let mut rgb: Vec<u8> = vec![0u8; pixels.len().saturating_mul(3)];
    {
        let dst = rgb.as_chunks_mut::<3>().0;
        for (dst_px, src_px) in dst.iter_mut().zip(pixels) {
            dst_px[0] = src_px[0];
            dst_px[1] = src_px[1];
            dst_px[2] = src_px[2];
        }
    }
    let png_bytes = encode_png(out_width, u32::try_from(out_height).unwrap_or(1), &rgb)?;

    Ok(ScreenshotResult {
        png_bytes,
        width_px: out_width,
        height_px: u32::try_from(out_height).unwrap_or(1),
        cols,
        rows: u16::try_from(capture_rows).unwrap_or(u16::MAX),
        render_us: 0,
    })
}

fn encode_png(width_px: u32, height_px: u32, rgb: &[u8]) -> Result<Vec<u8>, EngineError> {
    let mut encoded = Vec::new();
    let mut encoder = png::Encoder::new(&mut encoded, width_px, height_px);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fastest);
    let mut writer = encoder
        .write_header()
        .map_err(|e| EngineError::Encode(format!("png header: {e}")))?;
    writer
        .write_image_data(rgb)
        .map_err(|e| EngineError::Encode(format!("png data: {e}")))?;
    writer
        .finish()
        .map_err(|e| EngineError::Encode(format!("png finish: {e}")))?;
    Ok(encoded)
}
