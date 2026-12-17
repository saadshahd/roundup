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
