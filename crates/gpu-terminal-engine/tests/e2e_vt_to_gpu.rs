use gpu_renderer::CellText;
use gpu_terminal_engine::{
    EditingKey, EngineError, FontConfig, GhosttyBackend, GpuTerminal, GpuTerminalManager,
    KeyAction, MacKeyEvent, RenderError, Rgba, ScreenshotOptions, ScreenshotScope, Size,
    TerminalBackend, TerminalEngineEvent, ThemePalette, keys,
};
use std::time::Instant;

fn dark_theme() -> ThemePalette {
    let color = |v: u8| Rgba {
        r: v,
        g: v,
        b: v,
        a: 255,
    };
    ThemePalette {
        fg: color(220),
        bg: color(20),
        cursor: color(200),
        selection_bg: color(80),
        selection_fg: None,
        ansi: [color(100); 16],
    }
}

fn inputs(events: Vec<TerminalEngineEvent>) -> Vec<Vec<u8>> {
    events
        .into_iter()
        .filter_map(|event| match event {
            TerminalEngineEvent::Input { bytes, .. } => Some(bytes),
            _ => None,
        })
        .collect()
}

#[test]
fn e2e_daemon_reply_suppression_color_scheme_and_input_encoding()
-> Result<(), Box<dyn std::error::Error>> {
    let mut backend = GhosttyBackend::new(Size { cols: 20, rows: 4 }, dark_theme())?;

    backend.write(b"hi\x1b[c\x1b[5n\x1b[?996n");
    let replies = inputs(backend.drain_events());
    assert!(
        replies.iter().all(|bytes| !bytes.starts_with(b"\x1b[?6")),
        "DA1 is the Daemon's to answer: {replies:?}"
    );
    assert!(replies.iter().any(|bytes| bytes.as_slice() == b"\x1b[0n"));
    assert!(replies.iter().any(|bytes| bytes.starts_with(b"\x1b[?997;")));

    let frame = backend.frame()?;
    let first = frame.rows_data.first().and_then(|row| row.cells.first());
    assert_eq!(
        first.map(|cell| cell.text.clone()),
        Some(CellText::Char('h'))
    );

    let chord = backend.key_input(
        keys::GHOSTTY_KEY_F,
        gpu_terminal_engine::GHOSTTY_MODS_SUPER,
        KeyAction::Press,
        None,
    )?;
    assert!(!chord);
    assert!(inputs(backend.drain_events()).is_empty());

    assert!(backend.key_input(keys::GHOSTTY_KEY_A, 0, KeyAction::Press, Some("a"))?);
    assert_eq!(inputs(backend.drain_events()), vec![b"a".to_vec()]);

    let erase_line = MacKeyEvent {
        key: EditingKey::Backspace,
        ctrl: false,
        alt: false,
        shift: false,
        meta: true,
        composing: false,
    };
    assert!(backend.editing_key(erase_line));
    assert_eq!(inputs(backend.drain_events()), vec![b"\x15".to_vec()]);
    Ok(())
}

#[test]
fn e2e_backend_commit_paste_and_turn_fold_selection() -> Result<(), Box<dyn std::error::Error>> {
    let mut backend = GhosttyBackend::new(Size { cols: 40, rows: 8 }, dark_theme())?;

    backend.commit_text("é");
    assert_eq!(
        inputs(backend.drain_events()),
        vec!["é".as_bytes().to_vec()]
    );

    backend.write(b"\x1b[?2004h");
    backend.drain_events();
    assert!(backend.paste("ab")?);
    assert_eq!(
        inputs(backend.drain_events()).concat(),
        b"\x1b[200~ab\x1b[201~".to_vec()
    );

    for command in ["echo one", "echo two"] {
        backend.write(b"\x1b]133;A\x07$ \x1b]133;B\x07");
        backend.write(command.as_bytes());
        backend.write(b"\r\n\x1b]133;C\x07out\r\n\x1b]133;D;0\x07");
    }
    assert!(!backend.tracker().has_folded_turns());
    assert!(backend.select_turn(0, false).is_some());
    assert!(backend.toggle_turn_fold(0));
    assert_eq!(backend.tracker().folded_turns(), vec![0]);
    Ok(())
}

#[test]
fn gt5_live_frame_omits_turn_gutter_over_column_zero() -> Result<(), Box<dyn std::error::Error>> {
    let mut theme = dark_theme();
    theme.ansi[1] = Rgba {
        r: 240,
        g: 60,
        b: 60,
        a: 255,
    };
    theme.ansi[2] = Rgba {
        r: 166,
        g: 227,
        b: 161,
        a: 255,
    };

    let marked_stream = concat!(
        "\x1b]133;A\x07-> \x1b]133;B\x07git status\r\n\x1b]133;C\x07On branch main\r\n\x1b]133;D;0\x07",
        "\x1b]133;A\x07-> \x1b]133;B\x07false\r\n\x1b]133;C\x07You failed\r\n\x1b]133;D;1\x07",
        "\x1b]133;A\x07-> \x1b]133;B\x07not done",
    )
    .as_bytes();
    let plain_stream = concat!(
        "-> git status\r\nOn branch main\r\n",
        "-> false\r\nYou failed\r\n",
        "-> not done",
    )
    .as_bytes();

    let mut backend = GhosttyBackend::new(Size { cols: 40, rows: 8 }, theme)?;
    backend.write(marked_stream);
    assert_eq!(backend.turns().len(), 3);
    assert!(
        backend.frame()?.gutter_marks.is_empty(),
        "live frame must not paint turn gutter marks over column 0"
    );

    let (marked, plain) = match (
        GpuTerminal::new_headless(Size { cols: 40, rows: 8 }, FontConfig::default(), theme),
        GpuTerminal::new_headless(Size { cols: 40, rows: 8 }, FontConfig::default(), theme),
    ) {
        (Ok(marked), Ok(plain)) => (marked, plain),
        (Err(EngineError::Render(RenderError::AdapterUnavailable(_))), _)
        | (_, Err(EngineError::Render(RenderError::AdapterUnavailable(_)))) => return Ok(()),
        (Err(err), _) | (_, Err(err)) => return Err(err.into()),
    };

    marked.session().write(marked_stream);
    plain.session().write(plain_stream);
    assert_eq!(marked.session().turns().len(), 3);
    assert!(marked.session().frame()?.gutter_marks.is_empty());
    assert_eq!(
        marked.drawing().render_rgba()?,
        plain.drawing().render_rgba()?,
        "live GPU frame with OSC 133 turns must match unmarked column-0 pixels"
    );

    let manager = GpuTerminalManager::new();
    manager.insert("marked".to_owned(), marked)?;
    let with_gutter = manager.screenshot_png(
        "marked",
        &ScreenshotOptions {
            scope: ScreenshotScope::Viewport,
            dpr: 2.0,
            max_height_px: None,
            include_gutter: true,
        },
    )?;
    let without_gutter = manager.screenshot_png(
        "marked",
        &ScreenshotOptions {
            scope: ScreenshotScope::Viewport,
            dpr: 2.0,
            max_height_px: None,
            include_gutter: false,
        },
    )?;
    assert_ne!(
        with_gutter.png_bytes, without_gutter.png_bytes,
        "explicit include_gutter screenshots still paint turn gutter marks"
    );
    Ok(())
}

fn fixture(name: &str) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tools/gpu-terminal-verify/fixtures.py"
    );
    let out = std::process::Command::new("python3")
        .args([script, "--stdout", name])
        .output()?;
    assert!(out.status.success(), "fixtures.py {name} failed");
    Ok(out.stdout)
}

#[test]
fn e2e_gt13_kitty_image_placement_renders() -> Result<(), Box<dyn std::error::Error>> {
    let bytes = fixture("osc_protocol")?;
    let mut backend = GhosttyBackend::new(Size { cols: 80, rows: 24 }, dark_theme())?;
    backend.write(&bytes);
    let frame = backend.frame()?;

    assert_eq!(frame.placements.len(), 1, "{:?}", frame.placements);
    let placement = &frame.placements[0];
    assert_eq!(placement.image_id, 7);
    assert_eq!((placement.cols, placement.rows), (4, 2));
    let apc = bytes
        .windows(3)
        .position(|w| w == b"\x1b_G")
        .ok_or("fixture has a Kitty graphics sequence")?;
    let mut before = GhosttyBackend::new(Size { cols: 80, rows: 24 }, dark_theme())?;
    before.write(&bytes[..apc]);
    let cursor = before.frame()?.cursor;
    assert_eq!(
        (placement.col, placement.row),
        (cursor.col, cursor.row),
        "placement sits at the cursor cell where the sequence arrived"
    );
    let (col, row) = (usize::from(placement.col), usize::from(placement.row));

    let Some(terminal) = make_terminal(80, 24)? else {
        return Ok(());
    };
    terminal.session().write(&bytes);
    let (pixels, width, height, png) = render_png(&terminal)?;
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let cell_w = width as usize / 80;
    let cell_h = height as usize / 24;
    let at = |x: usize, y: usize| {
        let i = (y * width as usize + x) * 4;
        pixels[i..i + 4].to_vec()
    };
    let sample = |dx: usize, dy: usize| {
        at(
            (col + dx) * cell_w + cell_w / 2,
            (row + dy) * cell_h + cell_h / 2,
        )
    };
    let near =
        |got: Vec<u8>, want: [u8; 3]| got[..3].iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 8);
    let quadrants = [
        (sample(0, 0), [255, 0, 0]),
        (sample(3, 0), [0, 255, 0]),
        (sample(0, 1), [0, 0, 255]),
        (sample(3, 1), [255, 255, 255]),
    ];
    for (got, want) in quadrants {
        assert!(near(got.clone(), want), "want {want:?}, got {got:?}");
    }
    Ok(())
}

#[test]
fn e2e_gt17_session_placement_matches_backend() -> Result<(), Box<dyn std::error::Error>> {
    let bytes = fixture("osc_protocol")?;
    let mut backend = GhosttyBackend::new(Size { cols: 80, rows: 24 }, dark_theme())?;
    backend.write(&bytes);
    let expected = backend.frame()?.placements;
    assert_eq!(expected.len(), 1, "{expected:?}");

    let Some(terminal) = make_terminal(80, 24)? else {
        return Ok(());
    };
    terminal.session().write(&bytes);
    let placements = terminal.session().frame()?.placements;
    assert_eq!(placements, expected, "session placement equals backend's");
    let placement = &placements[0];
    assert_eq!(placement.image_id, 7);
    let (col, row) = (usize::from(placement.col), usize::from(placement.row));
    let (cols, rows) = (usize::from(placement.cols), usize::from(placement.rows));

    let (pixels, width, height, _) = render_png(&terminal)?;
    let cell_w = width as usize / 80;
    let cell_h = height as usize / 24;
    let sample = |c: usize, r: usize| {
        let i = ((r * cell_h + cell_h / 2) * width as usize + c * cell_w + cell_w / 2) * 4;
        [pixels[i], pixels[i + 1], pixels[i + 2]]
    };
    let near = |got: [u8; 3], want: [u8; 3]| got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 8);
    let quadrants = [
        (sample(col, row), [255, 0, 0]),
        (sample(col + cols - 1, row), [0, 255, 0]),
        (sample(col, row + rows - 1), [0, 0, 255]),
        (sample(col + cols - 1, row + rows - 1), [255, 255, 255]),
    ];
    for (got, want) in quadrants {
        assert!(near(got, want), "want {want:?}, got {got:?}");
    }
    let colors = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 255]];
    for (c, r) in [
        (col + cols, row),
        (col, row + rows),
        (col + cols, row + rows),
    ] {
        let got = sample(c, r);
        assert!(
            colors.iter().all(|w| !near(got, *w)),
            "cell ({c},{r}) outside span holds image pixel {got:?}"
        );
    }
    Ok(())
}

#[test]
fn e2e_gt14_flood_and_tui_fixture_renders() -> Result<(), Box<dyn std::error::Error>> {
    let mut backend = GhosttyBackend::new(
        Size {
            cols: 120,
            rows: 40,
        },
        dark_theme(),
    )?;
    let bytes = fixture("flood_and_tui")?;
    assert_eq!(bytes.len(), 2 * 1024 * 1024);
    for chunk in bytes.chunks(16 * 1024) {
        backend.write(chunk);
    }
    let frame = backend.frame()?;

    let text = |row: usize| -> String {
        frame.rows_data[row]
            .cells
            .iter()
            .map(|cell| match &cell.text {
                CellText::Char(c) => *c,
                _ => ' ',
            })
            .collect()
    };
    assert!(
        bytes.windows(8).any(|w| w == b"\x1b[?1049h"),
        "fixture enters the alternate screen"
    );
    assert!(text(0).starts_with('┌') && text(0).trim_end().ends_with('┐'));
    assert!(text(1).contains("roundup tui"));
    let tail = bytes
        .iter()
        .rposition(|&b| b == 0x1b)
        .map_or(0, |at| bytes[at..].iter().filter(|&&b| b == b'x').count());
    let painted: usize = (0..40)
        .map(|row| text(row).chars().filter(|&c| c == 'x').count())
        .sum();
    assert_eq!(painted, tail, "every padding byte reached the grid");
    let overwritten = tail.saturating_sub(118).div_ceil(120) + 1;
    for row in std::iter::once(1).chain(2 + overwritten..39) {
        let line = text(row);
        assert!(
            line.starts_with('│') && line.trim_end().ends_with('│'),
            "row {row}"
        );
    }
    assert!(text(39).starts_with('└') && text(39).trim_end().ends_with('┘'));

    backend.write(b"\x1b[?1049l");
    let primary = backend.frame()?;
    let first: String = primary.rows_data[0]
        .cells
        .iter()
        .map(|cell| match &cell.text {
            CellText::Char(c) => *c,
            _ => ' ',
        })
        .collect();
    assert!(
        !first.contains('┌') && !first.contains("roundup tui"),
        "leaving the alternate screen restores the primary screen: {first:?}"
    );
    Ok(())
}

fn make_terminal(cols: u16, rows: u16) -> Result<Option<GpuTerminal>, EngineError> {
    match GpuTerminal::new_headless(Size { cols, rows }, FontConfig::default(), dark_theme()) {
        Ok(terminal) => Ok(Some(terminal)),
        Err(EngineError::Render(RenderError::AdapterUnavailable(_))) => Ok(None),
        Err(error) => Err(error),
    }
}

fn encode_png(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, png::EncodingError> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(rgba)?;
    Ok(out)
}

fn decode_png(bytes: &[u8]) -> Result<(Vec<u8>, u32, u32), png::DecodingError> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info()?;
    let mut buffer = vec![0; reader.output_buffer_size().unwrap_or(0)];
    let info = reader.next_frame(&mut buffer)?;
    buffer.truncate(info.buffer_size());
    Ok((buffer, info.width, info.height))
}

type Rendered = (Vec<u8>, u32, u32, Vec<u8>);

fn render_png(terminal: &GpuTerminal) -> Result<Rendered, Box<dyn std::error::Error>> {
    let rgba = terminal.drawing().render_rgba()?;
    let (width, height) = terminal.session().viewport_px();
    let bytes = encode_png(&rgba, width, height)?;
    let (decoded, decoded_width, decoded_height) = decode_png(&bytes)?;
    assert_eq!((decoded_width, decoded_height), (width, height));
    assert_eq!(decoded, rgba);
    Ok((decoded, width, height, bytes))
}

fn longest_run(pixels: &[u8], width: u32, height: u32, bg: [u8; 4]) -> u32 {
    let mut best = 0;
    for y in 0..height as usize {
        let stride = width as usize * 4;
        let mut run = 0;
        let mut previous: Option<&[u8]> = None;
        for pixel in pixels
            .chunks(stride)
            .skip(y)
            .take(1)
            .flat_map(|row| row.chunks(4))
        {
            if pixel == bg || previous.is_some_and(|last| last != pixel) {
                run = u32::from(pixel != bg);
            } else {
                run += 1;
            }
            previous = Some(pixel);
            best = best.max(run);
        }
    }
    best
}

#[test]
fn e2e_ligatures_and_styles_vt_renders_crisp_png() -> Result<(), Box<dyn std::error::Error>> {
    let Some(terminal) = make_terminal(40, 6)? else {
        return Ok(());
    };
    let (blank, width, height, _) = render_png(&terminal)?;
    terminal.session().write("-> => == != <= >=\r\n".as_bytes());
    terminal
        .session()
        .write(b"\x1b[1mbold\x1b[0m \x1b[3mitalic\x1b[0m \x1b[4munder\x1b[0m\r\n");
    terminal
        .session()
        .write("\u{250c}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2510}\r\n".as_bytes());
    terminal
        .session()
        .write("\u{2502}      \u{2502}\r\n".as_bytes());
    let (drawn, _, _, bytes) = render_png(&terminal)?;
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    assert_ne!(blank, drawn);

    let metrics_width = width / 40;
    let edge = longest_run(&drawn, width, height, [20, 20, 20, 255]);
    assert!(
        edge >= metrics_width * 6,
        "box-drawing top edge is broken: longest run {edge}px, cell {metrics_width}px"
    );
    Ok(())
}

#[test]
fn e2e_unicode_bidi_emoji_vt_renders_crisp_png() -> Result<(), Box<dyn std::error::Error>> {
    let Some(terminal) = make_terminal(40, 8)? else {
        return Ok(());
    };
    let (blank, _, _, _) = render_png(&terminal)?;
    let lines = [
        "Arabic: \u{645}\u{631}\u{62d}\u{628}\u{627} 123 abc",
        "Hebrew: \u{5e9}\u{5dc}\u{5d5}\u{5dd} abc",
        "CJK: \u{65e5}\u{672c}\u{8a9e}",
        "Emoji: \u{1f600} \u{1f680}",
    ];
    for line in lines {
        terminal.session().write(format!("{line}\r\n").as_bytes());
    }
    let (drawn, _, _, bytes) = render_png(&terminal)?;
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    assert_ne!(blank, drawn);

    let text = terminal.session().serialize().data;
    for line in lines {
        assert!(text.contains(line), "logical order lost for {line:?}");
    }
    terminal.session().write(b"\x1b[1;1H\x1b[2K\xe6\x97\xa5x");
    terminal.session().write(b"\x1b[6n");
    let reply = terminal
        .session()
        .drain_events()
        .into_iter()
        .find_map(|event| match event {
            TerminalEngineEvent::Input { bytes, .. } => Some(bytes),
            _ => None,
        });
    assert_eq!(
        reply,
        Some(b"\x1b[1;4R".to_vec()),
        "wide cell takes two columns"
    );
    Ok(())
}

#[test]
fn e2e_search_scroll_play_lines_serialize_and_manager() -> Result<(), Box<dyn std::error::Error>> {
    let Some(terminal) = make_terminal(20, 6)? else {
        return Ok(());
    };
    let long = "cargo test --workspace --all-features";
    terminal
        .session()
        .write(format!("$ {long}\r\nok\r\n").as_bytes());
    terminal
        .session()
        .set_printed_commands(vec![long.to_owned()]);
    let found = terminal.session().play_lines();
    assert_eq!(found.len(), 1, "a wrapped line is one play line: {found:?}");
    assert_eq!(found[0].command, long);

    for line in 0..30 {
        terminal
            .session()
            .write(format!("scroll {line}\r\n").as_bytes());
    }
    assert!(
        terminal.session().play_lines().is_empty(),
        "scrolled off the viewport"
    );
    let text = terminal.session().serialize().data;
    assert!(text.contains("scroll 29"));
    assert!(text.contains(long.split(' ').next().unwrap_or_default()));

    let manager = GpuTerminalManager::new();
    manager.insert("t0".to_owned(), terminal)?;
    assert_eq!(manager.len()?, 1);
    assert!(manager.remove("t0")?);
    Ok(())
}

fn status_kib(field: &str) -> Option<f64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|line| line.starts_with(field))?;
    line.split_whitespace().nth(1)?.parse().ok()
}

fn p95(samples: &mut [f64]) -> f64 {
    samples.sort_by(f64::total_cmp);
    let index = (samples.len() * 95 / 100).min(samples.len().saturating_sub(1));
    samples.get(index).copied().unwrap_or(f64::MAX)
}

#[test]
fn e2e_flood_and_tui_benchmark_and_p7_strict_gates() -> Result<(), Box<dyn std::error::Error>> {
    let Some(flood) = make_terminal(120, 40)? else {
        return Ok(());
    };
    let chunk = "flood line with some text 0123456789 abcdefghijklmnopqrstuvwxyz\r\n";
    let target = 2 * 1024 * 1024;
    let mut written = 0;
    while written < target {
        flood.session().write(chunk.as_bytes());
        written += chunk.len();
    }
    flood.drawing().render_rgba()?;

    let mut frames = Vec::new();
    for tick in 0..60 {
        flood
            .session()
            .write(format!("\x1b[{};1Htick {tick}", tick % 40 + 1).as_bytes());
        let started = Instant::now();
        flood.drawing().render_rgba()?;
        frames.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    let stats = flood.session().frame_stats();
    assert!(stats.rows_reused > 0 && stats.rows_shaped < 40, "{stats:?}");
    let frame_p95 = p95(&mut frames);

    let threads_before = status_kib("Threads:");
    let manager = GpuTerminalManager::new();
    drop(flood);
    for index in 0..10 {
        let Some(filled) = make_terminal(80, 24)? else {
            return Ok(());
        };
        for line in 0..10_000 {
            filled
                .session()
                .write(format!("terminal {index} line {line}\r\n").as_bytes());
        }
        filled.drawing().render_rgba()?;
        manager.insert(format!("t{index}"), filled)?;
    }
    let rss_mib = status_kib("VmRSS:").map(|kib| kib / 1024.0);
    let threads_flat = match (threads_before, status_kib("Threads:")) {
        (Some(before), Some(after)) => Some(after <= before + 2.0),
        _ => None,
    };

    let started = Instant::now();
    manager
        .get("t0")
        .ok_or("t0 missing")?
        .drawing()
        .resize(Size { cols: 60, rows: 24 })?;
    let reflow_ms = started.elapsed().as_secs_f64() * 1000.0;

    let report = format!(
        "{{\"gpu_frame_p95_ms\":{frame_p95},\"rss_10x_filled_mib\":{},\"resize_reflow_10k_ms\":{reflow_ms},\"threads_flat\":{}}}",
        rss_mib.map_or("null".to_owned(), |value| value.to_string()),
        threads_flat.map_or("null".to_owned(), |value| value.to_string()),
    );
    if let Ok(path) = std::env::var("GPU_TERMINAL_BENCH_OUT") {
        std::fs::write(path, &report)?;
    }
    if std::env::var_os("GPU_TERMINAL_BENCH_STRICT").is_some() {
        assert!(frame_p95 < 2.0, "{report}");
        assert!(rss_mib.is_none_or(|value| value < 100.0), "{report}");
        assert!(reflow_ms < 5.0, "{report}");
        assert!(threads_flat.is_none_or(|flat| flat), "{report}");
    }
    Ok(())
}

#[test]
fn gt4d_marked_text_is_drawn_at_the_cursor_cell_until_cleared()
-> Result<(), Box<dyn std::error::Error>> {
    let mut backend = GhosttyBackend::new(Size { cols: 20, rows: 4 }, dark_theme())?;
    backend.write(b"$ ");
    let plain = backend.frame()?;
    let cursor = plain.cursor;

    backend.set_preedit("ni hao");
    let composing = backend.frame()?;
    let row = &composing.rows_data[usize::from(cursor.row)];
    let drawn: String = row.cells[usize::from(cursor.col)..usize::from(cursor.col) + 6]
        .iter()
        .map(|cell| match cell.text {
            CellText::Char(ch) => ch,
            _ => ' ',
        })
        .collect();
    assert_eq!(drawn, "ni hao");
    assert!(
        row.cells[usize::from(cursor.col)]
            .flags
            .contains(gpu_renderer::CellFlags::UNDERLINE)
    );
    assert_eq!(composing.cursor.col, cursor.col + 6);
    assert!(inputs(backend.drain_events()).is_empty());

    backend.set_preedit("你好");
    let wide = backend.frame()?;
    let row = &wide.rows_data[usize::from(cursor.row)];
    let at = usize::from(cursor.col);
    assert_eq!(row.cells[at].text, CellText::Char('你'));
    assert!(
        row.cells[at + 1]
            .flags
            .contains(gpu_renderer::CellFlags::WIDE_SPACER)
    );
    assert_eq!(row.cells[at + 2].text, CellText::Char('好'));
    assert_eq!(wide.cursor.col, cursor.col + 4);

    backend.set_preedit("");
    let cleared = backend.frame()?;
    assert_eq!(
        cleared.rows_data[usize::from(cursor.row)],
        plain.rows_data[usize::from(cursor.row)]
    );
    assert_eq!(cleared.cursor.col, cursor.col);
    Ok(())
}

#[test]
fn gt11_gt19_sustained_scroll_reuses_rows_clears_hover_and_skips_clamped_noops()
-> Result<(), Box<dyn std::error::Error>> {
    let Some(terminal) = make_terminal(120, 40)? else {
        return Ok(());
    };
    let mut payload = String::with_capacity(2_500 * 100);
    for i in 0..2_500 {
        payload.push_str(&format!(
            "│ ● step {i:05}: https://example.com/path/{i} ok                                           │\r\n"
        ));
    }
    terminal.session().write(payload.as_bytes());
    terminal.session().drain_events();

    let metrics = terminal.session().cell_metrics();
    let hover_x = 12.0 + 22.0 * metrics.cell_width_px;
    let hover_y = 6.0 + 10.0 * metrics.cell_height_px;
    let hover_events = terminal.session().handle_mouse_event(
        gpu_terminal_engine::MouseAction::Motion,
        None,
        0,
        hover_x,
        hover_y,
        0,
    )?;
    assert!(
        hover_events
            .iter()
            .any(|ev| matches!(ev, TerminalEngineEvent::HoverLink(Some(_)))),
        "expected active link hover before scroll"
    );

    let initial = terminal.session().frame()?;
    assert_eq!(initial.rows_data.len(), 40);

    let scroll_events = terminal.session().scroll(-1);
    assert!(
        !scroll_events
            .iter()
            .any(|ev| matches!(ev, TerminalEngineEvent::HoverLink(None))),
        "scrolling re-derives hover under the stationary pointer instead of clearing it"
    );

    let after_one = terminal.session().frame()?;
    assert!(
        !after_one.dirty,
        "pure scroll frame must not force full-frame dirty"
    );
    let clean_rows = after_one.rows_data.iter().filter(|row| !row.dirty).count();
    let dirty_rows = after_one.rows_data.iter().filter(|row| row.dirty).count();
    assert_eq!(clean_rows, 39, "39 shifted rows should stay clean");
    assert_eq!(dirty_rows, 1, "only newly exposed top row should be dirty");

    let started = Instant::now();
    for _ in 0..2_000 {
        let _ = terminal.session().scroll(-1);
    }
    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    assert!(
        elapsed_ms < 500.0,
        "2000 boxed+hovered scrolls took {elapsed_ms:.1} ms (expected < 500 ms)"
    );

    let _ = terminal.session().scroll(-100_000);
    assert!(
        terminal.session().scroll(-1).is_empty(),
        "scroll clamped at top of scrollback must emit no events"
    );

    let _ = terminal.session().scroll_to_bottom();
    let _ = terminal.session().frame()?;
    let sel_y = 6.0 + 1.5 * metrics.cell_height_px;
    let _ = terminal.session().handle_mouse_event(
        gpu_terminal_engine::MouseAction::Press,
        Some(gpu_terminal_engine::MouseButton::Left),
        0,
        12.0 + 2.0 * metrics.cell_width_px,
        sel_y,
        3,
    )?;
    let with_selection = terminal.session().frame()?;
    assert!(
        with_selection.rows_data[1]
            .cells
            .iter()
            .any(|cell| cell.flags.contains(gpu_renderer::CellFlags::SELECTED)),
        "selection mutation must invalidate scroll-only reuse"
    );
    Ok(())
}
