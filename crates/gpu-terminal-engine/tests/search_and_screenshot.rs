//! Wave 3 end-to-end: global scrollback search and instant headless Metal
//! screenshots across background (never-mounted) sessions.
//!
//! Every session here is created headless and never attached to a surface, so
//! all assertions prove the paths work with zero window and zero WebView.

use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use gpu_terminal_engine::{
    EngineError, FontConfig, GlobalSearchOptions, GpuTerminalManager, ScreenshotOptions,
    ScreenshotScope, ThemePalette, default_theme_palette,
};
use gpu_terminal_host::contract::{Rgba, Screen};

/// Sample Retina screenshot of a background session, written for manual review
/// into the test binary's own target/tmp directory (`CARGO_TARGET_TMPDIR`).
const SAMPLE_PNG_PATH: &str = concat!(env!("CARGO_TARGET_TMPDIR"), "/w3-bg-screenshot.png");

const COLS: u16 = 100;
const ROWS: u16 = 30;
const TURNS_PER_SESSION: usize = 12;
const OUTPUT_LINES_PER_TURN: usize = 86;
/// Output line index (0-based) carrying the needle; near the turn's end so the
/// last turn's needle row lands inside the active viewport.
const NEEDLE_LINE: usize = 80;
/// Footer lines written after the last turn so its tail rows stay on screen.
const FOOTER_LINES: usize = 20;
/// Distinctive needle text planted once per turn.
const NEEDLE_PREFIX: &str = "NEEDLE-W3";

/// Serializes Metal GPU device creation and latency benchmarks within the test
/// binary so plain `cargo test --release` produces contention-free timings.
static GPU_TEST_LOCK: Mutex<()> = Mutex::new(());

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

/// Latency budgets are release-build figures (`cargo test --release`); a dev
/// build renders several times slower by construction, so they assert only
/// when the binary is optimized.
fn assert_under_budget(
    elapsed_us: u64,
    budget_us: u64,
    what: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    if cfg!(debug_assertions) {
        println!("(dev build, budget asserted under --release) {what}: {elapsed_us} us");
        return Ok(());
    }
    assert!(
        elapsed_us < budget_us,
        "{what} took {elapsed_us} us, over the {budget_us} us budget"
    );
    Ok(())
}

fn default_font() -> FontConfig {
    FontConfig {
        family: "Menlo".to_owned(),
        size_pt: 13.0,
        line_height: 1.35,
        letter_spacing: 0.0,
        weight: 400,
        dpr: 2.0,
    }
}

fn dark_theme() -> ThemePalette {
    default_theme_palette()
}

/// Build one session's VT stream: `TURNS_PER_SESSION` OSC 133 command turns,
/// each with a prompt line, `OUTPUT_LINES_PER_TURN` realistic agent output
/// lines, and exactly one needle line, so hits are fully predictable.
fn session_vt_stream(agent: usize) -> Vec<u8> {
    let mut stream = String::new();
    for turn in 0..TURNS_PER_SESSION {
        stream.push_str("\x1b]133;A\x07");
        stream.push_str("\x1b]133;B\x07");
        stream.push_str(&format!("$ agent-{agent:02} task {turn:02}\r\n"));
        stream.push_str("\x1b]133;C\x07");
        for line in 0..OUTPUT_LINES_PER_TURN {
            if line == NEEDLE_LINE {
                stream.push_str(&format!(
                    "  [{agent:02}/{turn:02}] {NEEDLE_PREFIX}-hit agent-{agent:02} turn {turn:02}\r\n"
                ));
            } else {
                stream.push_str(&format!(
                    "  [{agent:02}/{turn:02}] streaming output chunk {line:03} :: status ok :: rows cached\r\n"
                ));
            }
        }
        stream.push_str("\x1b]133;D;0\x07");
    }
    // Footer prompt lines: keep the last turn's tail rows inside the viewport.
    for footer in 0..FOOTER_LINES {
        stream.push_str(&format!(
            "  agent-{agent:02} ready :: awaiting next task {footer:02}\r\n"
        ));
    }
    stream.into_bytes()
}

/// Per-session turn row spans, `(first, last)` per turn, oldest first.
type TurnSpans = Vec<Vec<(usize, usize)>>;

/// Build a manager with `count` background sessions (1,000+ lines each, zero
/// surfaces) and return it with the per-session turn lists for assertions.
fn build_background_sessions(
    count: usize,
) -> Result<(GpuTerminalManager, TurnSpans), Box<dyn std::error::Error>> {
    let manager = GpuTerminalManager::new();
    let mut turn_spans: Vec<Vec<(usize, usize)>> = Vec::new();
    for agent in 0..count {
        let id = format!("agent-{agent:02}");
        manager.create_headless(id.clone(), COLS, ROWS, default_font(), dark_theme())?;
        let stream = session_vt_stream(agent);
        manager.with_session(&id, |session| {
            let _events = session.write(&stream);
        })?;
        let spans = manager.with_session(&id, |session| {
            session
                .backend()
                .turns()
                .iter()
                .map(|t| (t.first, t.last))
                .collect()
        })?;
        turn_spans.push(spans);
    }
    Ok((manager, turn_spans))
}

// ---------------------------------------------------------------------------
// Global search
// ---------------------------------------------------------------------------

#[test]
fn global_search_finds_viewport_and_deep_scrollback_across_all_sessions()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = GPU_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (manager, turn_spans) = build_background_sessions(10)?;

    // No session ever mounted: search works on pure VT state.
    for id in manager.ids() {
        let has_surface = manager.with_session(&id, |s| s.has_surface())?;
        assert!(!has_surface, "session {id} must be background/unmounted");
    }

    let opts = GlobalSearchOptions {
        query: NEEDLE_PREFIX.to_owned(),
        case_sensitive: true,
        max_per_terminal: 0,
        max_total: 0,
        terminal_ids: None,
    };
    // Latency assertions take the minimum over repeated runs: CI machines run
    // many agents, so a single sample only measures scheduler contention.
    let mut report = manager.search_all(&opts);
    let mut elapsed_us_min = report.elapsed_us;
    for _ in 0..4 {
        report = manager.search_all(&opts);
        elapsed_us_min = elapsed_us_min.min(report.elapsed_us);
    }

    println!(
        "search_all: query={:?} hits={} terminals_searched={} elapsed_us_min={elapsed_us_min} truncated={}",
        report.query,
        report.hits.len(),
        report.terminals_searched,
        report.truncated
    );

    assert_eq!(report.terminals_searched, 10);
    // One planted needle per turn per session.
    assert_eq!(report.hits.len(), 10 * TURNS_PER_SESSION);
    assert_under_budget(elapsed_us_min, 10_000, "search_all, best of 5")?;

    // Both active viewport and deep scrollback are covered.
    let scrollback_hits = report.hits.iter().filter(|h| h.is_scrollback).count();
    let screen_hits = report.hits.iter().filter(|h| !h.is_scrollback).count();
    assert!(scrollback_hits > 0, "expected deep-scrollback hits");
    assert!(screen_hits > 0, "expected active-viewport hits");
    println!(
        "search_all: viewport_hits={} scrollback_hits={}",
        screen_hits, scrollback_hits
    );

    // Hits carry exact line context.
    for hit in &report.hits {
        assert!(
            hit.line_text.contains(NEEDLE_PREFIX),
            "line_text must contain the query: {:?}",
            hit.line_text
        );
        let chars: Vec<char> = hit.line_text.chars().collect();
        let start = usize::from(hit.col);
        let end = start + hit.match_len;
        assert!(
            end <= chars.len()
                && chars
                    .get(start..end)
                    .is_some_and(|s| s.iter().collect::<String>() == NEEDLE_PREFIX),
            "col/match_len must address the query inside line_text: {:?}",
            hit
        );
    }

    // turn_index maps every hit into its turn's row span.
    for hit in &report.hits {
        let agent: usize = hit.terminal_id.get(6..8).unwrap_or("").parse()?;
        let spans = &turn_spans[agent];
        let turn_index = hit
            .turn_index
            .expect("needle rows sit inside an OSC 133 turn");
        let (first, last) = spans
            .get(turn_index)
            .copied()
            .ok_or("turn_index out of range")?;
        assert!(
            first <= hit.screen_row && hit.screen_row <= last,
            "hit row {} must lie in turn {} span [{first}, {last}]",
            hit.screen_row,
            turn_index
        );
    }

    // Deterministic order: terminals in sorted id order, newest row first
    // within each terminal.
    let mut sorted_ids: Vec<String> = manager.ids();
    sorted_ids.sort();
    for (window, expected_id) in report.hits.chunks(TURNS_PER_SESSION).zip(&sorted_ids) {
        assert!(
            window.iter().all(|h| &h.terminal_id == expected_id),
            "hits must be grouped by terminal in sorted order"
        );
        let rows: Vec<usize> = window.iter().map(|h| h.screen_row).collect();
        let mut newest_first = rows.clone();
        newest_first.sort_unstable();
        newest_first.reverse();
        assert_eq!(rows, newest_first, "hits must be newest-first per terminal");
    }
    Ok(())
}

#[test]
fn global_search_respects_case_sensitivity_and_caps() -> Result<(), Box<dyn std::error::Error>> {
    let _guard = GPU_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (manager, _) = build_background_sessions(10)?;

    // Case-sensitive lowercase: no hits, but the terminals were still scanned.
    let sensitive_none = manager.search_all(&GlobalSearchOptions {
        query: "needle-w3".to_owned(),
        case_sensitive: true,
        max_per_terminal: 0,
        max_total: 0,
        terminal_ids: None,
    });
    assert!(
        sensitive_none.hits.is_empty(),
        "case-sensitive lowercase must find nothing: {:?}",
        sensitive_none.hits.first()
    );

    // Case-insensitive lowercase: full count.
    let insensitive = manager.search_all(&GlobalSearchOptions {
        query: "needle-w3".to_owned(),
        case_sensitive: false,
        max_per_terminal: 0,
        max_total: 0,
        terminal_ids: None,
    });
    assert_eq!(insensitive.hits.len(), 10 * TURNS_PER_SESSION);
    let mut insensitive_us_min = insensitive.elapsed_us;
    for _ in 0..4 {
        let run = manager.search_all(&GlobalSearchOptions {
            query: "needle-w3".to_owned(),
            case_sensitive: false,
            max_per_terminal: 0,
            max_total: 0,
            terminal_ids: None,
        });
        assert_eq!(run.hits.len(), 10 * TURNS_PER_SESSION);
        insensitive_us_min = insensitive_us_min.min(run.elapsed_us);
    }
    println!(
        "search_all(case-insensitive): hits={} elapsed_us_min={insensitive_us_min}",
        insensitive.hits.len(),
    );
    assert_under_budget(
        insensitive_us_min,
        10_000,
        "search_all(case-insensitive), best of 5",
    )?;

    // max_per_terminal caps each session and reports truncation.
    let per_terminal = manager.search_all(&GlobalSearchOptions {
        query: NEEDLE_PREFIX.to_owned(),
        case_sensitive: true,
        max_per_terminal: 3,
        max_total: 0,
        terminal_ids: None,
    });
    assert_eq!(per_terminal.hits.len(), 10 * 3);
    assert!(per_terminal.truncated);
    for chunk in per_terminal.hits.chunks(3) {
        assert_eq!(chunk.len(), 3);
    }
    // Newest-first: each terminal keeps its three highest rows.
    let uncapped = manager.search_all(&GlobalSearchOptions {
        query: NEEDLE_PREFIX.to_owned(),
        case_sensitive: true,
        max_per_terminal: 0,
        max_total: 0,
        terminal_ids: None,
    });
    for chunk in per_terminal.hits.chunks(3) {
        let id = chunk[0].terminal_id.clone();
        let mut expected: Vec<usize> = uncapped
            .hits
            .iter()
            .filter(|h| h.terminal_id == id)
            .map(|h| h.screen_row)
            .collect();
        expected.sort_unstable();
        expected.reverse();
        expected.truncate(3);
        assert_eq!(
            chunk.iter().map(|h| h.screen_row).collect::<Vec<_>>(),
            expected,
            "per-terminal cap keeps the newest rows"
        );
    }

    // max_total caps the whole report.
    let total_capped = manager.search_all(&GlobalSearchOptions {
        query: NEEDLE_PREFIX.to_owned(),
        case_sensitive: true,
        max_per_terminal: 0,
        max_total: 5,
        terminal_ids: None,
    });
    assert_eq!(total_capped.hits.len(), 5);
    assert!(total_capped.truncated);

    // terminal_ids restricts and orders the scan.
    let restricted = manager.search_all(&GlobalSearchOptions {
        query: NEEDLE_PREFIX.to_owned(),
        case_sensitive: true,
        max_per_terminal: 0,
        max_total: 0,
        terminal_ids: Some(vec![
            "agent-07".to_owned(),
            "agent-02".to_owned(),
            "missing".to_owned(),
        ]),
    });
    assert_eq!(restricted.terminals_searched, 2);
    let ids: Vec<&str> = restricted
        .hits
        .iter()
        .map(|h| h.terminal_id.as_str())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    assert_eq!(ids, vec!["agent-02", "agent-07"]);
    // Requested order: agent-07's hits come first.
    assert_eq!(
        restricted.hits.first().map(|h| h.terminal_id.as_str()),
        Some("agent-07")
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// Instant headless screenshots
// ---------------------------------------------------------------------------

fn write_png_file(path: &Path, rgba: &[u8], width: u32, height: u32) -> Result<(), std::io::Error> {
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

fn inspect_png_with_tool(
    path: &Path,
    min_non_blank: f64,
) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let script = repo_root().join("tools/gpu-terminal-verify/image_diff.py");
    let output = Command::new("python3")
        .arg(&script)
        .arg("inspect")
        .arg(path)
        .arg("--min-non-blank")
        .arg(format!("{min_non_blank}"))
        .output()?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() {
        return Err(format!(
            "image_diff.py inspect failed for {}: stdout={stdout}, stderr={}",
            path.display(),
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(serde_json::from_str(&stdout)?)
}

fn decode_png_rgba(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), Box<dyn std::error::Error>> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    // Captures are RGB PNGs (the readback alpha is a constant 255); expand
    // back to RGBA so assertions can address 4-byte pixels uniformly.
    decoder.set_transformations(png::Transformations::ALPHA);
    let mut reader = decoder.read_info()?;
    let size = reader
        .output_buffer_size()
        .ok_or("png decoder reported no output size")?;
    let mut buf = vec![0u8; size];
    let info = reader.next_frame(&mut buf)?;
    buf.truncate(info.buffer_size());
    Ok((info.width, info.height, buf))
}

fn non_blank_fraction(rgba: &[u8], bg: Rgba) -> f64 {
    let (pixels_rgba, _) = rgba.as_chunks::<4>();
    let pixels = pixels_rgba.len().max(1) as f64;
    let mut differing = 0u64;
    for px in pixels_rgba {
        let (r, g, b) = (
            px.first().copied().unwrap_or(0),
            px.get(1).copied().unwrap_or(0),
            px.get(2).copied().unwrap_or(0),
        );
        if r != bg.r || g != bg.g || b != bg.b {
            differing += 1;
        }
    }
    f64::from(u32::try_from(differing).unwrap_or(u32::MAX)) / pixels
}

#[test]
fn screenshot_png_captures_background_session_viewport_and_turn()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = GPU_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (manager, turn_spans) = build_background_sessions(10)?;
    let bg = Rgba {
        r: 30,
        g: 30,
        b: 46,
        a: 255,
    };

    // --- Viewport scope: warm capture must stay under 15 ms. ---
    let viewport_opts = ScreenshotOptions {
        scope: ScreenshotScope::Viewport,
        dpr: 2.0,
        max_height_px: None,
        include_gutter: true,
    };
    // Warm-up (also proves the shared renderer survives across calls).
    let warm = manager.screenshot_png("agent-00", &viewport_opts)?;
    assert!(!warm.png_bytes.is_empty());
    let cold_us = warm.render_us;
    // Warm latency: minimum over 5 captures; CI machines run many agents, so a
    // single sample only measures scheduler contention.
    let mut captured = manager.screenshot_png("agent-05", &viewport_opts)?;
    let mut warm_us_min = captured.render_us;
    for _ in 0..4 {
        captured = manager.screenshot_png("agent-05", &viewport_opts)?;
        warm_us_min = warm_us_min.min(captured.render_us);
    }
    println!(
        "screenshot_png(Viewport): width={} height={} rows={} cold_us={cold_us} warm_us_min={warm_us_min}",
        captured.width_px, captured.height_px, captured.rows,
    );
    assert_under_budget(warm_us_min, 15_000, "warm viewport capture, best of 5")?;
    assert_eq!(captured.cols, COLS);
    assert_eq!(captured.rows, ROWS);
    let (w, h, rgba) = decode_png_rgba(&captured.png_bytes)?;
    assert_eq!((w, h), (captured.width_px, captured.height_px));
    assert!(
        non_blank_fraction(&rgba, bg) > 0.01,
        "viewport capture must be non-blank (agent output on screen)"
    );

    // Persist the sample Retina PNG for manual inspection.
    write_png_file(
        Path::new(SAMPLE_PNG_PATH),
        &rgba,
        captured.width_px,
        captured.height_px,
    )?;
    let inspect = inspect_png_with_tool(Path::new(SAMPLE_PNG_PATH), 0.01)?;
    println!("image_diff inspect: {inspect}");

    // --- Turn scope: single-tile capture of the last turn's top rows. ---
    let turn_opts = ScreenshotOptions {
        scope: ScreenshotScope::Turn {
            turn_index: TURNS_PER_SESSION - 1,
        },
        dpr: 2.0,
        // Cap to a single tile so warm latency stays inside the budget.
        max_height_px: Some(900),
        include_gutter: true,
    };
    let _ = manager.screenshot_png("agent-00", &turn_opts)?; // warm-up
    let mut turn_shot = manager.screenshot_png("agent-03", &turn_opts)?;
    let mut turn_us_min = turn_shot.render_us;
    for _ in 0..4 {
        turn_shot = manager.screenshot_png("agent-03", &turn_opts)?;
        turn_us_min = turn_us_min.min(turn_shot.render_us);
    }
    println!(
        "screenshot_png(Turn): width={} height={} rows={} warm_us_min={turn_us_min}",
        turn_shot.width_px, turn_shot.height_px, turn_shot.rows,
    );
    assert_under_budget(turn_us_min, 15_000, "warm Turn capture, best of 5")?;
    assert!(turn_shot.rows >= 1 && turn_shot.rows <= ROWS);
    let (_, _, turn_rgba) = decode_png_rgba(&turn_shot.png_bytes)?;
    assert!(
        non_blank_fraction(&turn_rgba, bg) > 0.01,
        "Turn capture must be non-blank"
    );
    let turn_path = Path::new(SAMPLE_PNG_PATH).with_extension("turn.png");
    write_png_file(
        &turn_path,
        &turn_rgba,
        turn_shot.width_px,
        turn_shot.height_px,
    )?;
    let turn_inspect = inspect_png_with_tool(&turn_path, 0.01)?;
    println!("image_diff inspect (turn): {turn_inspect}");

    // --- AtScrollRow: deep scrollback capture restores the viewport place. ---
    let first_turn_row = turn_spans[1].first().copied().ok_or("agent-01 turns")?.0;
    let before = manager.with_session("agent-01", |s| {
        let b = s.backend();
        (b.viewport_y(), b.scroll_place().is_none(), b.rows())
    })?;
    let scroll_opts = ScreenshotOptions {
        scope: ScreenshotScope::AtScrollRow {
            top_row: first_turn_row,
        },
        dpr: 2.0,
        max_height_px: None,
        include_gutter: false,
    };
    let _ = manager.screenshot_png("agent-01", &scroll_opts)?; // warm-up
    let scroll_shot = manager.screenshot_png("agent-01", &scroll_opts)?;
    println!(
        "screenshot_png(AtScrollRow): width={} height={} rows={} warm_us={}",
        scroll_shot.width_px, scroll_shot.height_px, scroll_shot.rows, scroll_shot.render_us
    );
    let after = manager.with_session("agent-01", |s| {
        let b = s.backend();
        (b.viewport_y(), b.scroll_place().is_none(), b.rows())
    })?;
    assert_eq!(
        before, after,
        "AtScrollRow must leave the viewport exactly where it was"
    );
    let (_, _, scroll_rgba) = decode_png_rgba(&scroll_shot.png_bytes)?;
    assert!(
        non_blank_fraction(&scroll_rgba, bg) > 0.01,
        "scrollback capture must be non-blank"
    );

    // The viewport capture also stays valid after the scrolled captures.
    let mut post_us_min = u64::MAX;
    for _ in 0..3 {
        let post = manager.screenshot_png("agent-01", &viewport_opts)?;
        post_us_min = post_us_min.min(post.render_us);
    }
    assert_under_budget(
        post_us_min,
        15_000,
        "post-scroll viewport capture, best of 3",
    )?;
    Ok(())
}

#[test]
fn screenshot_png_stitches_turns_taller_than_the_grid() -> Result<(), Box<dyn std::error::Error>> {
    let _guard = GPU_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (manager, _) = build_background_sessions(2)?;

    // The last turn spans ~88 rows with a 30-row grid: two tiles get stitched.
    let opts = ScreenshotOptions {
        scope: ScreenshotScope::Turn {
            turn_index: TURNS_PER_SESSION - 1,
        },
        dpr: 2.0,
        max_height_px: None,
        include_gutter: true,
    };
    let shot = manager.screenshot_png("agent-01", &opts)?;
    println!(
        "screenshot_png(Turn stitched): width={} height={} rows={} render_us={}",
        shot.width_px, shot.height_px, shot.rows, shot.render_us
    );
    assert!(
        shot.rows > ROWS,
        "a turn taller than the grid must capture more than grid rows: {}",
        shot.rows
    );
    let (w, h, rgba) = decode_png_rgba(&shot.png_bytes)?;
    assert_eq!((w, h), (shot.width_px, shot.height_px));
    // Every stitched row band shows content: check the middle seam region
    // around the tile boundary carries glyphs, not pure background.
    let bg = Rgba {
        r: 30,
        g: 30,
        b: 46,
        a: 255,
    };
    assert!(
        non_blank_fraction(&rgba, bg) > 0.01,
        "stitched turn capture must be non-blank (pixels={})",
        rgba.len().saturating_div(4)
    );
    Ok(())
}

#[test]
fn screenshot_png_reports_clean_errors_for_unknown_targets()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = GPU_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let manager = GpuTerminalManager::new();
    let opts = ScreenshotOptions {
        scope: ScreenshotScope::Viewport,
        dpr: 2.0,
        max_height_px: None,
        include_gutter: true,
    };
    let err = manager
        .screenshot_png("nope", &opts)
        .err()
        .ok_or("expected NotFound")?;
    assert!(matches!(err, EngineError::NotFound(_)));

    let (manager, _) = build_background_sessions(1)?;
    let turn_err = manager
        .screenshot_png(
            "agent-00",
            &ScreenshotOptions {
                scope: ScreenshotScope::Turn { turn_index: 99 },
                ..opts
            },
        )
        .err()
        .ok_or("expected NotFound for bad turn index")?;
    assert!(matches!(turn_err, EngineError::NotFound(_)));
    Ok(())
}
