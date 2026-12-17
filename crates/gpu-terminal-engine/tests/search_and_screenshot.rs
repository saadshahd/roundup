use gpu_terminal_engine::{
    EngineError, FontConfig, GpuTerminalManager, GpuTerminalSession, RenderError, Rgba, Size,
    ThemePalette, global_search, screenshot_png,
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

fn session() -> Result<Option<GpuTerminalSession>, EngineError> {
    let size = Size { cols: 30, rows: 6 };
    match GpuTerminalSession::new_headless(size, FontConfig::default(), dark_theme()) {
        Ok(session) => Ok(Some(session)),
        Err(EngineError::Render(RenderError::AdapterUnavailable(_))) => Ok(None),
        Err(error) => Err(error),
    }
}

#[test]
fn t7_global_search_spans_terminals_with_char_ranges() -> Result<(), Box<dyn std::error::Error>> {
    let (Some(mut a), Some(mut b)) = (session()?, session()?) else {
        return Ok(());
    };
    a.write("héllo Needle\r\nnone\r\n".as_bytes());
    b.write(b"x needle needle\r\n");
    let manager = GpuTerminalManager::new();
    manager.insert("a", a)?;
    manager.insert("b", b)?;

    let hits = global_search(&manager, &["a", "b"], "NEEDLE")?;
    let found: Vec<_> = hits
        .iter()
        .map(|h| (h.terminal_id.as_str(), h.line, h.start, h.end))
        .collect();
    assert_eq!(found, [("a", 0, 6, 12), ("b", 0, 2, 8), ("b", 0, 9, 15)]);
    assert!(global_search(&manager, &["a"], "")?.is_empty());
    assert!(matches!(
        global_search(&manager, &["missing"], "x"),
        Err(EngineError::NotFound(_))
    ));
    Ok(())
}

#[test]
fn t2_screenshot_png_decodes_to_the_rendered_frame() -> Result<(), Box<dyn std::error::Error>> {
    let Some(mut session) = session()? else {
        return Ok(());
    };
    session.write(b"shot");
    let bytes = screenshot_png(&mut session)?;
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info()?;
    let mut buffer = vec![0; reader.output_buffer_size().unwrap_or(0)];
    let info = reader.next_frame(&mut buffer)?;
    assert_eq!((info.width, info.height), session.viewport_px());
    assert_eq!(buffer[..info.buffer_size()], session.render_rgba()?[..]);
    Ok(())
}
