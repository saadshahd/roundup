//! Instant headless Metal screenshots of any registered session.
//!
//! Captures render through one lazily-created, process-shared headless
//! [`GpuTerminalRenderer`], so an unmounted background session is captured with
//! zero WebView, zero OS window, and no per-call Metal device initialization.
//! The captured session's own renderer, viewport place, grid, and event queue
//! are left untouched: viewport moves for [`ScreenshotScope::AtScrollRow`] and
//! [`ScreenshotScope::Turn`] apply to the VT state directly and are restored
//! before the call returns, and any VT events they produce are drained and
//! discarded, never surfaced to the host.
//!
//! The shared renderer lives in a module-level `Mutex` rather than a
//! `GpuTerminalManager` field so sibling waves can merge their `manager.rs`
//! method additions with zero conflicts; only one manager is expected per
//! process, and the renderer reconfigures itself when the capture font differs
//! from the previous capture.
//!
//! Taller turns are captured in stitched viewport tiles: each tile scrolls the
//! VT viewport, renders the session grid at the shared renderer's tile height,
//! and copies only the rows inside the turn into the output image, so tile
//! seams align with the renderer's per-row pixel rounding.

use std::sync::Mutex;
use std::time::Instant;

use ghostty_vt::ScrollViewport;
use gpu_renderer::{CellMetrics, FontConfig, GpuTerminalRenderer};
use gpu_terminal_host::contract::{Screen, TurnRow};

use crate::EngineError;
use crate::frame_bridge::FrameBridge;
use crate::manager::GpuTerminalManager;
use crate::session::GpuTerminalSession;

/// Default crisp framing padding, mirroring `session.rs` (`left`, `top`, CSS px).
const DEFAULT_PADDING_LEFT_CSS: f32 = 6.0;
const DEFAULT_PADDING_TOP_CSS: f32 = 3.0;

/// Which part of a terminal to capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenshotScope {
    /// Exactly what the session's viewport shows right now.
    Viewport,
    /// The grid-height window whose top sits on an absolute buffer row.
    AtScrollRow {
        /// Absolute buffer row (`0` = oldest scrollback row) for the top edge.
        top_row: usize,
    },
    /// A specific OSC 133 turn, top-aligned; turns taller than the grid are
    /// captured in stitched viewport tiles.
    Turn {
        /// Position in the terminal's turn list (oldest first).
        turn_index: usize,
    },
}

/// Options for [`GpuTerminalManager::screenshot_png`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenshotOptions {
    /// What to frame.
    pub scope: ScreenshotScope,
    /// Device pixel ratio for the capture (Retina uses `2.0`).
    pub dpr: f32,
    /// Cap the capture height in physical pixels by trimming rows from the
    /// bottom; `None` captures the whole scope.
    pub max_height_px: Option<u32>,
    /// Draw the OSC 133 turn gutter bars along the left edge.
    pub include_gutter: bool,
}

/// One encoded PNG capture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenshotResult {
    /// PNG-encoded bytes of the capture (RGB: the GPU readback's alpha is a
    /// constant opaque 255, so it is dropped during the crop pass).
    pub png_bytes: Vec<u8>,
    /// Physical image width in pixels.
    pub width_px: u32,
    /// Physical image height in pixels.
    pub height_px: u32,
    /// Terminal grid columns captured.
    pub cols: u16,
    /// Terminal rows captured (`Turn` trims to `max_height_px`; `Viewport` and
    /// `AtScrollRow` capture the full grid height).
    pub rows: u16,
    /// Wall time from scope resolution to finished PNG encode, microseconds.
    pub render_us: u64,
}

/// Identity the shared renderer must hold to capture a given session.
#[derive(Clone, Debug, PartialEq)]
struct CaptureKey {
    font: FontConfig,
}

struct SharedCapture {
    renderer: GpuTerminalRenderer,
    key: CaptureKey,
    /// Per-terminal capture bridge, kept across captures so a warm capture of
    /// the same terminal takes the `FrameBridge` clean fast path and the
    /// renderer reuses its cached shaped rows instead of reshaping every row.
    capture_bridges: CaptureBridges,
}

/// Capture bridge keyed by the terminal it syncs; a terminal switch rebuilds.
#[derive(Default)]
struct CaptureBridges {
    terminal: Option<String>,
    bridge: Option<FrameBridge>,
}

/// Process-shared headless renderer slot; `Err` carries the device-creation
/// failure so every later capture reports it instead of retrying Metal init.
static SHARED_CAPTURE: Mutex<Option<Result<SharedCapture, String>>> = Mutex::new(None);

impl GpuTerminalManager {
    /// Capture a PNG of any registered session — mounted or background — with
    /// no OS window, no WebView, and no per-call Metal device creation.
    ///
    /// The session's viewport place is restored exactly after
    /// [`ScreenshotScope::AtScrollRow`] and [`ScreenshotScope::Turn`]
    /// captures, and VT events from the temporary viewport moves are drained
    /// and discarded rather than surfaced to the host.
    pub fn screenshot_png(
        &self,
        terminal_id: &str,
        opts: &ScreenshotOptions,
    ) -> Result<ScreenshotResult, EngineError> {
        let started = Instant::now();
        let handle = self
            .get(terminal_id)
            .ok_or_else(|| EngineError::NotFound(terminal_id.to_owned()))?;
        let mut session = handle
            .lock()
            .map_err(|e| EngineError::LockPoisoned(e.to_string()))?;

        let dpr = sanitize_dpr(opts.dpr);
        let font = capture_font(session.backend(), dpr);

        let saved_viewport = session.backend().viewport_y();
        // Acquire the shared renderer, resolve the scope against its measured
        // metrics, then render the plan's tiles.
        let (plan, mut result) = with_shared_capture(&font, |shared| {
            let metrics = shared.renderer.cell_metrics();
            let plan = resolve_scope(session.backend(), opts.scope, opts.max_height_px, metrics)?;
            let result = capture_tiles(
                terminal_id,
                &mut session,
                &mut shared.renderer,
                &mut shared.capture_bridges,
                &plan,
                opts,
                dpr,
            )?;
            Ok((plan, result))
        })?;

        // Restore the user's viewport place exactly; drain any events the
        // temporary scroll produced so hosts never see them.
        if plan.restore_viewport {
            session
                .backend_mut()
                .terminal_mut()
                .scroll_viewport(ScrollViewport::Row(saved_viewport))
                .map_err(EngineError::Vt)?;
        }
        let _ = session.backend_mut().drain_events();

        result.render_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
        Ok(result)
    }
}

/// A resolved capture plan: which rows to show and whether the viewport must be
/// restored afterwards.
struct CapturePlan {
    /// Absolute buffer row of the top edge of the capture.
    top_row: usize,
    /// Total terminal rows the capture shows.
    rows_captured: usize,
    /// `true` when the viewport was moved and must be restored.
    restore_viewport: bool,
}

fn resolve_scope(
    backend: &crate::backend::GhosttyBackend,
    scope: ScreenshotScope,
    max_height_px: Option<u32>,
    metrics: CellMetrics,
) -> Result<CapturePlan, EngineError> {
    let grid_rows = backend.rows();
    let total = backend.terminal().total_rows().unwrap_or(0);
    if total == 0 || grid_rows == 0 {
        return Err(EngineError::NotFound(format!(
            "terminal has no rows to capture (total={total})"
        )));
    }
    let row_cap = max_rows_for_height(max_height_px, metrics);

    match scope {
        ScreenshotScope::Viewport => Ok(CapturePlan {
            top_row: backend.viewport_y(),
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

/// Clamp a requested top row so a `grid_rows`-tall window stays inside the buffer.
fn clamp_top(top_row: usize, grid_rows: usize, total: usize) -> usize {
    top_row.min(total.saturating_sub(grid_rows))
}

/// Turn span for `turn_index`, or `NotFound` when the index is out of range.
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

/// Row budget implied by `max_height_px`, accounting for top and bottom padding.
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

/// Session font with the capture DPR applied.
fn capture_font(backend: &crate::backend::GhosttyBackend, dpr: f32) -> FontConfig {
    let mut font = backend.font().clone();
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

/// Borrow (creating on first use) the process-shared headless Metal renderer,
/// reconfiguring its font when the capture key differs from the last capture.
/// All renderer access happens under the slot lock, so no non-`'static` borrow
/// ever escapes it.
fn with_shared_capture<R>(
    font: &FontConfig,
    f: impl FnOnce(&mut SharedCapture) -> Result<R, EngineError>,
) -> Result<R, EngineError> {
    let mut slot = SHARED_CAPTURE
        .lock()
        .map_err(|e| EngineError::LockPoisoned(e.to_string()))?;
    // Create the shared renderer on first use; a failure is sticky so later
    // captures report it instead of retrying Metal device initialization.
    if slot.is_none() {
        match GpuTerminalRenderer::new_headless(1, 1, font.clone()) {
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
        // Cached shaped rows belong to the previous font.
        shared.capture_bridges = CaptureBridges::default();
    }
    f(shared)
}

/// Render the plan's tiles through the shared headless renderer and encode PNG.
fn capture_tiles(
    terminal_id: &str,
    session: &mut GpuTerminalSession,
    renderer: &mut GpuTerminalRenderer,
    capture_bridges: &mut CaptureBridges,
    plan: &CapturePlan,
    opts: &ScreenshotOptions,
    dpr: f32,
) -> Result<ScreenshotResult, EngineError> {
    let backend = session.backend();
    let cols = u16::try_from(backend.cols()).unwrap_or(u16::MAX);
    let grid_rows = backend.rows();
    let metrics = renderer.cell_metrics();
    let total = backend.terminal().total_rows().unwrap_or(0);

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
    let capture_rows = plan.rows_captured.min(total);
    let mut out: Vec<u8> = Vec::new();
    let mut out_height = 0usize;
    let mut out_width = 0u32;

    // Keep the capture bridge per terminal so warm captures take the clean
    // fast path and the renderer reuses its cached shaped rows.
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

    let mut produced = 0usize;
    while produced < capture_rows {
        let tile_rows = grid_rows.min(capture_rows.saturating_sub(produced));
        let wanted_top = plan
            .top_row
            .saturating_add(produced)
            .min(total.saturating_sub(1));
        // The viewport holds `grid_rows` rows; clamp the scroll target so the
        // tile stays inside the buffer, then read the wanted band from it.
        let scroll_top = clamp_top(wanted_top, grid_rows, total);
        session
            .backend_mut()
            .terminal_mut()
            .scroll_viewport(ScrollViewport::Row(scroll_top))
            .map_err(EngineError::Vt)?;

        let snapshot = bridge.sync(session.backend_mut(), metrics)?;
        let rgba = if opts.include_gutter {
            renderer.render_to_rgba(snapshot)?
        } else {
            let mut clean = snapshot.clone();
            clean.gutter_marks.clear();
            renderer.render_to_rgba(&clean)?
        };
        let (rw, rh) = renderer.viewport_px();
        out_width = out_width.max(rw);

        // Copy whole wanted rows out of this tile's readback, keeping the
        // renderer's own per-row pixel rounding so tile seams align exactly.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let stride = (rw as usize).saturating_mul(4);
        if stride == 0 {
            return Err(EngineError::Encode("zero-width capture".to_owned()));
        }
        for captured_idx in 0..tile_rows {
            let viewport_row = wanted_top
                .saturating_add(captured_idx)
                .saturating_sub(scroll_top);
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
        produced = produced.saturating_add(tile_rows);
    }

    if out.is_empty() {
        return Err(EngineError::Encode("empty capture".to_owned()));
    }
    // Strip the readback's constant-opaque alpha channel in one pass: RGB
    // shrinks the DEFLATE input (and the PNG) by a quarter with no visual loss.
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

/// Encode packed RGB bytes as a PNG with fast compression settings.
fn encode_png(width_px: u32, height_px: u32, rgb: &[u8]) -> Result<Vec<u8>, EngineError> {
    let mut encoded = Vec::new();
    let mut encoder = png::Encoder::new(&mut encoded, width_px, height_px);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    // `Compression::Fastest` pairs fdeflate's ultra-fast DEFLATE with Filter::Up,
    // the combination the png crate documents as fastest with small output;
    // `Compression::Fast` instead runs adaptive filtering, 5 filters per row.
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
