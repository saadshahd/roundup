use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use gpu_terminal_engine::{
    FontConfig, FrameSnapshot, GhosttyBackend, GpuTerminalSession, Screen, default_theme_palette,
};

// The inspection PNG lives in the test binary's own target/tmp directory
// (`CARGO_TARGET_TMPDIR`), so the test runs on any machine.
const FOLDED_PNG_PATH: &str = concat!(env!("CARGO_TARGET_TMPDIR"), "/w3-folded-turn.png");

static GPU_TEST_LOCK: Mutex<()> = Mutex::new(());

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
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

fn inspect_png_with_p7(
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
    let parsed: serde_json::Value = serde_json::from_str(&stdout)?;
    Ok(parsed)
}

fn emit_turn(
    buf: &mut Vec<u8>,
    cwd: Option<&str>,
    prompt_prefix: &str,
    command: &str,
    status_osc: Option<&str>,
    output_lines: &[String],
    exit_code: Option<i32>,
) {
    if let Some(dir) = cwd {
        buf.extend_from_slice(format!("\x1b]7;file://localhost{dir}\x07").as_bytes());
    }
    buf.extend_from_slice(b"\x1b]133;A\x07");
    buf.extend_from_slice(prompt_prefix.as_bytes());
    buf.extend_from_slice(b"\x1b]133;B\x07");
    buf.extend_from_slice(command.as_bytes());
    buf.extend_from_slice(b"\r\n");
    buf.extend_from_slice(b"\x1b]133;C\x07");
    if let Some(osc) = status_osc {
        buf.extend_from_slice(osc.as_bytes());
    }
    for line in output_lines {
        buf.extend_from_slice(line.as_bytes());
        buf.extend_from_slice(b"\r\n");
    }
    if let Some(code) = exit_code {
        buf.extend_from_slice(format!("\x1b]133;D;{code}\x07").as_bytes());
    }
}

fn snapshot_row_text(snapshot: &FrameSnapshot, row_idx: usize) -> String {
    let Some(row) = snapshot.rows_data.get(row_idx) else {
        return String::new();
    };
    let mut text = String::with_capacity(row.cells.len());
    let mut utf8 = [0u8; 4];
    for cell in &row.cells {
        let s = cell.text.as_str(&mut utf8);
        if s.is_empty() {
            text.push(' ');
        } else {
            text.push_str(s);
        }
    }
    text.trim_end().to_owned()
}

#[test]
fn w3_reflow_120_to_50_to_100_keeps_every_turn_anchor_and_output_exact()
-> Result<(), Box<dyn std::error::Error>> {
    let mut backend = GhosttyBackend::new(120, 32)?;
    let mut stream = Vec::new();

    struct Spec {
        cwd: String,
        command: String,
        exit: Option<i32>,
        status_state: Option<String>,
        lines: Vec<String>,
    }

    let mut specs = Vec::new();
    for t in 0..6usize {
        let cwd = format!("/workspace/service-{t}");
        let command = format!("run-step-{t} --workers=4 --check-reflow");
        let exit = match t {
            0 | 2 | 4 => Some(0),
            1 => Some(1),
            3 => Some(2),
            _ => None, // Turn 5 stays running
        };
        let status_state = match t {
            1 => Some("error".to_owned()),
            5 => Some("working".to_owned()),
            _ => Some("done".to_owned()),
        };
        let status_osc = status_state.as_ref().map(|st| {
            format!(
                "\x1b]7501;state={st};title=Step%20{t};progress={}\x07",
                (t + 1) * 15
            )
        });
        // 180 lines per turn -> 1,080+ total output lines across 6 turns, with 88-char lines
        // that fit on 1 row at 120 cols, wrap to 2 rows at 50 cols, and unwrap at 100 cols.
        let mut lines = Vec::with_capacity(180);
        for i in 0..180usize {
            if i == 0 {
                lines.push(format!(
                    "TURN{t}-FIRST-LINE :: payload={}::END0",
                    "abcdefghij".repeat(5)
                ));
            } else if i == 179 {
                lines.push(format!(
                    "TURN{t}-LAST-LINE :: payload={}::TAIL179",
                    "0123456789".repeat(5)
                ));
            } else {
                lines.push(format!(
                    "t{t:02}-line-{i:03} :: {}",
                    "x".repeat(42 + (i % 35))
                ));
            }
        }
        let prompt = format!("$ [p{t}] ");
        emit_turn(
            &mut stream,
            Some(&cwd),
            &prompt,
            &command,
            status_osc.as_deref(),
            &lines,
            exit,
        );
        specs.push(Spec {
            cwd,
            command,
            exit,
            status_state,
            lines,
        });
    }

    let _ = backend.write_and_collect(&stream);

    for &(cols, rows) in &[(120u16, 32u16), (50u16, 32u16), (100u16, 32u16)] {
        if cols != 120 {
            backend.resize_grid(cols, rows)?;
        }
        let turns = backend.semantic_turns();
        assert_eq!(
            turns.len(),
            specs.len(),
            "at {cols}x{rows}: expected {} turns, got {}",
            specs.len(),
            turns.len()
        );

        for (idx, (turn, spec)) in turns.iter().zip(specs.iter()).enumerate() {
            assert_eq!(turn.turn_index, idx, "cols={cols} turn {idx} index");
            assert_eq!(
                turn.command.as_deref(),
                Some(spec.command.as_str()),
                "cols={cols} turn {idx} command drifted"
            );
            assert_eq!(
                turn.cwd.as_deref(),
                Some(spec.cwd.as_str()),
                "cols={cols} turn {idx} cwd drifted"
            );
            assert_eq!(
                turn.exit_code,
                spec.exit.map(i64::from),
                "cols={cols} turn {idx} exit_code drifted"
            );
            assert_eq!(
                turn.running,
                spec.exit.is_none(),
                "cols={cols} turn {idx} running flag drifted"
            );
            assert_eq!(
                turn.program_status.as_ref().map(|s| s.state.as_str()),
                spec.status_state.as_deref(),
                "cols={cols} turn {idx} program_status drifted"
            );

            // Verify start_row literally sits on this turn's prompt line.
            let prompt_line = backend
                .line_trimmed(turn.start_row)
                .ok_or("missing start_row")?;
            assert!(
                prompt_line.contains(&format!("[p{idx}]")),
                "cols={cols} turn {idx} start_row={} drifted; line={prompt_line:?}",
                turn.start_row
            );

            // Verify output_start_row literally sits on this turn's first output line.
            let out_start = turn.output_start_row.ok_or("missing output_start_row")?;
            let first_out_line = backend
                .line_trimmed(out_start)
                .ok_or("missing first output row")?;
            assert!(
                first_out_line.starts_with(&format!("TURN{idx}-FIRST-LINE")),
                "cols={cols} turn {idx} output_start_row={out_start} drifted; line={first_out_line:?}"
            );

            // Verify end_row literally sits on the tail of this turn's final output line
            // (including the wrapped tail row at 50 cols!).
            let last_out_line = backend
                .line_trimmed(turn.end_row)
                .ok_or("missing end_row")?;
            assert!(
                last_out_line.contains("::TAIL179"),
                "cols={cols} turn {idx} end_row={} drifted; line={last_out_line:?}",
                turn.end_row
            );

            // Verify exact logical output extraction across reflow with ZERO drift.
            let expected_output = spec.lines.join("\n");
            let actual_output = backend
                .copy_turn_output(idx)
                .ok_or("copy_turn_output returned None")?;
            assert_eq!(
                actual_output, expected_output,
                "cols={cols} turn {idx} copy_turn_output drifted"
            );
        }

        // At 50 cols, lines wrapped heavily so total row span must exceed 120-col span.
        if cols == 50 {
            let t0 = turns.first().ok_or("missing t0")?;
            assert!(
                t0.output_lines > 250,
                "expected heavy wrap at 50 cols (>250 rows), got {}",
                t0.output_lines
            );
        }
        // At 100 cols, lines unwrapped cleanly back to 180 output rows.
        if cols == 100 {
            let t0 = turns.first().ok_or("missing t0")?;
            assert_eq!(
                t0.output_lines, 180,
                "expected exact unwrap back to 180 rows at 100 cols"
            );
        }
    }

    Ok(())
}

#[test]
fn w3_folded_turn_collapses_200_lines_to_one_summary_row_and_renders_metal_png()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = GPU_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    let theme = default_theme_palette();
    let mut session = GpuTerminalSession::new_headless(96, 22, default_font(), theme)?;

    let mut stream = Vec::new();
    // Turn 0: short check (unfolded)
    emit_turn(
        &mut stream,
        Some("/Users/saad.shahd/repos/roundup"),
        "\x1b[32mdev@mac\x1b[0m:\x1b[34m~/roundup\x1b[0m$ ",
        "cargo check -p gpu-terminal-engine",
        None,
        &["    Finished `dev` profile in 0.42s".to_owned()],
        Some(0),
    );
    // Turn 1: 200-line test suite output (will be folded to 1 crisp summary bar)
    let long_output: Vec<String> = (1..=200)
        .map(|i| format!("test semantic_turns::case_{i:03} ... \x1b[32mok\x1b[0m (0.{i:03}ms)"))
        .collect();
    emit_turn(
        &mut stream,
        Some("/Users/saad.shahd/repos/roundup"),
        "\x1b[32mdev@mac\x1b[0m:\x1b[34m~/roundup\x1b[0m$ ",
        "cargo test --release -p gpu-terminal-engine",
        None,
        &long_output,
        Some(0),
    );
    // Turn 2: short git status (unfolded)
    emit_turn(
        &mut stream,
        Some("/Users/saad.shahd/repos/roundup"),
        "\x1b[32mdev@mac\x1b[0m:\x1b[34m~/roundup\x1b[0m$ ",
        "git status --short",
        None,
        &[
            " M crates/gpu-terminal-engine/src/backend.rs".to_owned(),
            " M crates/gpu-terminal-engine/src/frame_bridge.rs".to_owned(),
            " A crates/gpu-terminal-engine/src/turns_ux.rs".to_owned(),
        ],
        Some(0),
    );
    // Turn 3: failing lint check (unfolded, exit 1)
    emit_turn(
        &mut stream,
        Some("/Users/saad.shahd/repos/roundup"),
        "\x1b[32mdev@mac\x1b[0m:\x1b[34m~/roundup\x1b[0m$ ",
        "cargo clippy -- -D warnings",
        None,
        &["\x1b[31merror\x1b[0m: unused variable `drift`".to_owned()],
        Some(1),
    );
    // Live active prompt with cursor
    stream.extend_from_slice(
        b"\x1b]133;A\x07\x1b[32mdev@mac\x1b[0m:\x1b[34m~/roundup\x1b[0m$ \x1b]133;B\x07git diff --stat",
    );

    let _ = session.write(&stream);
    assert_eq!(session.semantic_turns().len(), 5);
    assert!(session.folded_turns().is_empty());

    // Toggle fold on Turn 1 (200 lines) -> true; set_turn_folded round-trip.
    assert!(session.toggle_turn_fold(1));
    assert_eq!(session.folded_turns(), vec![1]);
    session.set_turn_folded(1, false);
    assert!(session.folded_turns().is_empty());
    session.set_turn_folded(1, true);
    assert_eq!(session.folded_turns(), vec![1]);

    // Render real Metal GPU frame with Turn 1 folded!
    let (rgba, stats, _) = session.render_frame_rgba()?;
    assert!(
        stats.glyph_instances > 100,
        "expected rich folded render: {stats:?}"
    );

    // Verify exact FrameSnapshot projection:
    // Turn 0 (2 rows) + Folded Turn 1 (1 summary row!) + Turn 2 (4 rows) + Turn 3 (2 rows) + Live prompt (1 row) = 10 rows!
    let snapshot = session.last_frame_snapshot();
    let rendered_lines: Vec<String> = (0..12).map(|r| snapshot_row_text(snapshot, r)).collect();

    assert!(
        rendered_lines
            .first()
            .is_some_and(|l| l.contains("cargo check -p gpu-terminal-engine")),
        "expected Turn 0 prompt at row 0, got {rendered_lines:#?}"
    );
    assert!(
        rendered_lines
            .get(1)
            .is_some_and(|l| l.contains("Finished `dev` profile")),
        "expected Turn 0 output at row 1, got {rendered_lines:#?}"
    );
    let summary_line = rendered_lines.get(2).ok_or("missing row 2")?;
    assert!(
        summary_line.contains("▸ cargo test --release -p gpu-terminal-engine")
            && summary_line.contains("200 lines hidden")
            && summary_line.contains("exit 0"),
        "expected crisp folded summary bar at row 2, got {summary_line:?}"
    );
    // Row 3 must immediately be Turn 2 (confirming all 200 lines collapsed to 1 row!).
    assert!(
        rendered_lines
            .get(3)
            .is_some_and(|l| l.contains("git status --short")),
        "expected Turn 2 prompt immediately at row 3, got {rendered_lines:#?}"
    );
    // Live active prompt and cursor must stay visible!
    assert!(
        rendered_lines.iter().any(|l| l.contains("git diff --stat")),
        "expected live active prompt visible in folded frame, got {rendered_lines:#?}"
    );
    assert!(
        snapshot.cursor.visible,
        "expected live cursor visible in folded frame"
    );

    // Verify the folded summary row has a distinct tinted background & 1-row gutter indicator.
    let summary_row = snapshot.rows_data.get(2).ok_or("missing summary row")?;
    let summary_bg = summary_row
        .cells
        .first()
        .map(|c| c.bg)
        .ok_or("missing summary cell")?;
    assert_ne!(
        summary_bg, snapshot.theme.bg,
        "folded summary bar must have a distinct fold-bar tint"
    );
    assert!(
        snapshot
            .gutter_marks
            .iter()
            .any(|m| m.start_row == 2 && m.end_row == 2),
        "expected 1-row TurnGutterMark on folded summary row 2, got {:?}",
        snapshot.gutter_marks
    );

    // Save real Metal PNG and verify via P7 image_diff.py inspect.
    let (w, h) = session.viewport_px();
    let png_path = Path::new(FOLDED_PNG_PATH);
    write_png(png_path, w, h, &rgba)?;
    let report = inspect_png_with_p7(png_path, 0.01)?;
    assert_eq!(
        report["passed"],
        serde_json::json!(true),
        "P7 inspect failed on w3-folded-turn.png: {report}"
    );

    Ok(())
}

#[test]
fn w3_sticky_prompt_header_tracks_scroll_position_and_clears_at_top()
-> Result<(), Box<dyn std::error::Error>> {
    let mut backend = GhosttyBackend::new(100, 24)?;
    let mut stream = Vec::new();

    let lines_100: Vec<String> = (1..=100)
        .map(|i| format!("build-log line {i:03}: compiling crate target"))
        .collect();
    emit_turn(
        &mut stream,
        Some("/repo/app"),
        "$ ",
        "cargo build --workspace",
        Some("\x1b]7501;state=done;title=Build%20complete\x07"),
        &lines_100,
        Some(0),
    );
    emit_turn(
        &mut stream,
        Some("/repo/app"),
        "$ ",
        "echo done",
        None,
        &["done".to_owned()],
        Some(0),
    );

    let _ = backend.write_and_collect(&stream);

    // Jump to top (row 0 = Turn 0 prompt): prompt row is visible -> NO sticky header.
    assert!(backend.jump_to_turn(0));
    assert_eq!(backend.viewport_y(), 0);
    assert!(
        backend.sticky_turn_header().is_none(),
        "sticky header must be None when prompt row is visible at viewport row 0"
    );

    // Scroll 30 lines down into Turn 0 -> StickyTurnHeader must match Turn 0 exactly.
    gpu_terminal_engine::TerminalBackend::scroll(&mut backend, 30);
    assert_eq!(backend.viewport_y(), 30);
    let sticky = backend
        .sticky_turn_header()
        .ok_or("expected StickyTurnHeader when scrolled inside 100-line turn")?;
    assert_eq!(sticky.turn_index, 0);
    assert_eq!(sticky.command.as_deref(), Some("cargo build --workspace"));
    assert_eq!(sticky.cwd.as_deref(), Some("/repo/app"));
    assert_eq!(sticky.exit_code, Some(0));
    assert!(!sticky.running);
    assert_eq!(sticky.output_lines, 100);
    assert!(!sticky.folded);
    assert_eq!(sticky.start_row, 0);
    assert_eq!(sticky.end_row, 100);
    assert_eq!(
        sticky.program_status.as_ref().map(|s| s.state.as_str()),
        Some("done")
    );

    // Scroll back to top -> clears sticky header.
    gpu_terminal_engine::TerminalBackend::scroll(&mut backend, -30);
    assert_eq!(backend.viewport_y(), 0);
    assert!(
        backend.sticky_turn_header().is_none(),
        "scrolling back to top must clear StickyTurnHeader"
    );

    // Return to bottom so new streaming output stays in view, then start a live running 50-line turn
    // with OSC 7501 working status; sticky header must show live running status.
    gpu_terminal_engine::TerminalBackend::scroll_to_bottom(&mut backend);
    let mut live_stream = Vec::new();
    let live_lines: Vec<String> = (1..=50)
        .map(|i| format!("streaming metric sample {i:02}"))
        .collect();
    emit_turn(
        &mut live_stream,
        Some("/repo/bench"),
        "$ ",
        "cargo bench --all",
        Some("\x1b]7501;state=working;progress=64;title=Benchmarking\x07"),
        &live_lines,
        None,
    );
    let _ = backend.write_and_collect(&live_stream);

    let live_sticky = backend
        .sticky_turn_header()
        .ok_or("expected StickyTurnHeader for live running long turn")?;
    assert_eq!(live_sticky.turn_index, 2);
    assert_eq!(live_sticky.command.as_deref(), Some("cargo bench --all"));
    assert_eq!(live_sticky.cwd.as_deref(), Some("/repo/bench"));
    assert!(live_sticky.running);
    assert_eq!(live_sticky.exit_code, None);
    assert_eq!(live_sticky.output_lines, 50);
    assert_eq!(
        live_sticky
            .program_status
            .as_ref()
            .map(|s| (s.state.as_str(), s.progress)),
        Some(("working", Some(64)))
    );

    Ok(())
}

#[test]
fn w3_copy_turn_output_unwraps_soft_wrapped_lines_with_zero_trailing_spaces()
-> Result<(), Box<dyn std::error::Error>> {
    let mut backend = GhosttyBackend::new(60, 20)?;
    let mut stream = Vec::new();

    let wrapped_line = "SELECT id, name, payload FROM semantic_turns WHERE status = 'ok' ORDER BY created_at DESC LIMIT 500;";
    let short_line = "rows: 42";
    let unicode_line = "status: ✓ all 3 checks passed — 日本語テスト";

    // Turn 0: soft-wrapped SQL line + empty line + short line + unicode line
    emit_turn(
        &mut stream,
        Some("/db"),
        "$ ",
        "psql -c query",
        None,
        &[
            wrapped_line.to_owned(),
            String::new(),
            short_line.to_owned(),
            unicode_line.to_owned(),
        ],
        Some(0),
    );
    // Turn 1: empty output (C immediately followed by D;0)
    emit_turn(&mut stream, Some("/db"), "$ ", "true", None, &[], Some(0));
    // Turn 2: running turn without trailing newline
    stream.extend_from_slice(
        b"\x1b]133;A\x07$ \x1b]133;B\x07tail -f log\r\n\x1b]133;C\x07partial-live-line",
    );

    let _ = backend.write_and_collect(&stream);

    let expected_t0 = format!("{wrapped_line}\n\n{short_line}\n{unicode_line}");
    assert_eq!(
        backend.copy_turn_output(0).as_deref(),
        Some(expected_t0.as_str())
    );
    assert_eq!(backend.copy_turn_output(1).as_deref(), Some(""));
    assert_eq!(
        backend.copy_turn_output(2).as_deref(),
        Some("partial-live-line")
    );
    assert_eq!(backend.copy_turn_output(99), None);

    // Confirm zero trailing spaces on every line even after heavy narrowing to 32 cols and widening to 110 cols.
    for &(cols, rows) in &[(32u16, 20u16), (110u16, 20u16)] {
        backend.resize_grid(cols, rows)?;
        let out = backend
            .copy_turn_output(0)
            .ok_or("missing turn 0 output after resize")?;
        assert_eq!(out, expected_t0, "wrapped output drifted at {cols} cols");
        for line in out.lines() {
            assert_eq!(
                line,
                line.trim_end(),
                "found trailing padding spaces on line {line:?} at {cols} cols"
            );
        }
    }

    Ok(())
}

#[test]
fn w3_turn_minimap_ratios_align_and_jump_to_turn_works_after_reflow()
-> Result<(), Box<dyn std::error::Error>> {
    let mut backend = GhosttyBackend::new(120, 24)?;
    let mut stream = Vec::new();

    let counts = [15usize, 120, 45, 80];
    for (idx, &count) in counts.iter().enumerate() {
        let lines: Vec<String> = (0..count)
            .map(|i| format!("turn-{idx}-row-{i:03} :: {}", "payload-segment-".repeat(5)))
            .collect();
        let exit = if idx == 2 { Some(1) } else { Some(0) };
        emit_turn(
            &mut stream,
            Some("/work"),
            "$ ",
            &format!("step-{idx} --count={count}"),
            None,
            &lines,
            exit,
        );
    }

    let _ = backend.write_and_collect(&stream);

    let check_minimap =
        |b: &GhosttyBackend, label: &str| -> Result<(), Box<dyn std::error::Error>> {
            let map = b.turn_minimap();
            assert_eq!(map.entries.len(), 4, "{label}: expected 4 minimap entries");
            assert!(map.total_rows > 0, "{label}: total_rows must be > 0");
            assert!(
                (0.0..=1.0).contains(&map.viewport_top_ratio)
                    && (0.0..=1.0).contains(&map.viewport_height_ratio)
                    && map.viewport_top_ratio + map.viewport_height_ratio <= 1.0001,
                "{label}: invalid viewport ratios: {map:?}"
            );

            let mut prev_end = 0.0f64;
            for (idx, entry) in map.entries.iter().enumerate() {
                assert_eq!(entry.turn_index, idx);
                assert!(
                    entry.height_ratio > 0.0,
                    "{label}: turn {idx} height_ratio must be > 0"
                );
                assert!(
                    (entry.top_ratio - prev_end).abs() < 1e-6,
                    "{label}: turn {idx} top_ratio={} did not align with prev_end={prev_end}",
                    entry.top_ratio
                );
                assert!(
                    entry.command_preview.starts_with(&format!("step-{idx}")),
                    "{label}: unexpected command_preview {:?}",
                    entry.command_preview
                );
                prev_end = entry.top_ratio + entry.height_ratio;
            }
            assert!(
                prev_end <= 1.0001,
                "{label}: cumulative entry ratios exceeded 1.0: {prev_end}"
            );
            Ok(())
        };

    check_minimap(&backend, "120-cols")?;

    // Heavy reflow: 120 -> 50 cols (every 95-char line wraps to 2 rows!).
    backend.resize_grid(50, 24)?;
    check_minimap(&backend, "50-cols-reflow")?;

    // Jump directly to each turn after reflow and verify viewport lands on its exact prompt!
    for target in 0..4usize {
        assert!(
            backend.jump_to_turn(target),
            "jump_to_turn({target}) should succeed after reflow"
        );
        let turns = backend.semantic_turns();
        let expected_row = turns.get(target).ok_or("missing target turn")?.start_row;
        let vp_y = backend.viewport_y();
        assert_eq!(
            vp_y, expected_row,
            "viewport_y ({vp_y}) did not land on Turn {target}'s reflowed start_row ({expected_row})"
        );
        let top_line = backend
            .line_trimmed(vp_y)
            .ok_or("missing top viewport line")?;
        assert!(
            top_line.contains(&format!("step-{target}")),
            "viewport top line after jump_to_turn({target}) did not match: {top_line:?}"
        );

        let map = backend.turn_minimap();
        let entry = map.entries.get(target).ok_or("missing minimap entry")?;
        assert!(
            (map.viewport_top_ratio - entry.top_ratio).abs() < 1e-6,
            "minimap viewport_top_ratio ({}) != turn {target} top_ratio ({})",
            map.viewport_top_ratio,
            entry.top_ratio
        );
    }

    assert!(!backend.jump_to_turn(999));

    Ok(())
}
