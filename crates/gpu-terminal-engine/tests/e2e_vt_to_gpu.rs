use gpu_renderer::CellText;
use gpu_terminal_engine::{
    EditingKey, GhosttyBackend, KeyAction, MacKeyEvent, Rgba, Size, TerminalBackend,
    TerminalEngineEvent, ThemePalette, keys,
};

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
    let mut backend = GhosttyBackend::new(Size { cols: 80, rows: 24 }, dark_theme())?;
    let bytes = fixture("osc_protocol")?;
    let start = bytes
        .windows(4)
        .position(|w| w == b"\x1b_Ga")
        .expect("kitty APC in fixture");
    backend.write(b"\r\nrow\r\n");
    backend.write(&bytes[start..]);
    let frame = backend.frame()?;

    assert_eq!(frame.placements.len(), 1, "{:?}", frame.placements);
    let placement = &frame.placements[0];
    assert_eq!(placement.image_id, 7);
    assert_eq!((placement.cols, placement.rows), (4, 2));
    assert_eq!((placement.col, placement.row), (0, 2));

    let image = frame
        .images
        .iter()
        .find(|image| image.id == 7)
        .expect("image 7");
    assert_eq!((image.width, image.height), (2, 2));
    let pixel = |i: usize| image.rgba[i * 4..i * 4 + 4].to_vec();
    assert_eq!(pixel(0), [255, 0, 0, 255]);
    assert_eq!(pixel(1), [0, 255, 0, 255]);
    assert_eq!(pixel(2), [0, 0, 255, 255]);
    assert_eq!(pixel(3), [255, 255, 255, 255]);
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
    Ok(())
}
