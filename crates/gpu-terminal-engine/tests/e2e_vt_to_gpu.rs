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
