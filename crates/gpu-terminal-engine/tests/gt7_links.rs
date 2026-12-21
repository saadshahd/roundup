use gpu_terminal_engine::{
    EngineError, FontConfig, GHOSTTY_MODS_SUPER, GpuTerminal, GpuTerminalSession, HoverSegment,
    LinkHover, Mods, MouseAction, MouseButton, PrintedLink, Size, SurfaceRect, TerminalEngineEvent,
    default_theme_palette, keys,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn make_terminal(cols: u16, rows: u16, dpr: f64) -> Result<GpuTerminal, EngineError> {
    let font = FontConfig {
        dpr: dpr as f32,
        ..FontConfig::default()
    };
    let terminal = GpuTerminal::new_headless(Size { cols, rows }, font, default_theme_palette())?;
    let mut drawing = terminal.drawing();
    let _ = drawing.set_rect(
        SurfaceRect {
            x: 0.0,
            y: 0.0,
            width: f64::from(cols) * 12.0 + 32.0,
            height: f64::from(rows) * 24.0 + 32.0,
        },
        dpr,
        true,
    )?;
    drawing.resize(Size { cols, rows })?;
    drop(drawing);
    let _ = terminal.session().drain_events();
    Ok(terminal)
}

fn cell_center_px(session: &GpuTerminalSession, col: usize, row: usize) -> (f32, f32) {
    let metrics = session.cell_metrics();
    let dpr = metrics.dpr.max(1.0);
    let pad_x = (6.0 * dpr).round();
    let pad_y = (3.0 * dpr).round();
    let x = pad_x + (col as f32 + 0.5) * metrics.cell_width_px.round().max(1.0);
    let y = pad_y + (row as f32 + 0.5) * metrics.cell_height_px.round().max(1.0);
    (x, y)
}

fn click_cell(
    session: &mut GpuTerminalSession,
    col: usize,
    row: usize,
    mods: Mods,
) -> Result<Vec<TerminalEngineEvent>, EngineError> {
    let (x, y) = cell_center_px(session, col, row);
    let mut out =
        session.handle_mouse_event(MouseAction::Press, Some(MouseButton::Left), mods, x, y, 1)?;
    out.extend(session.handle_mouse_event(
        MouseAction::Motion,
        Some(MouseButton::Left),
        mods,
        x,
        y,
        1,
    )?);
    out.extend(session.handle_mouse_event(
        MouseAction::Release,
        Some(MouseButton::Left),
        mods,
        x,
        y,
        1,
    )?);
    Ok(out)
}

fn links_of(events: &[TerminalEngineEvent]) -> Vec<PrintedLink> {
    events
        .iter()
        .filter_map(|ev| match ev {
            TerminalEngineEvent::Link(link) => Some(link.clone()),
            _ => None,
        })
        .collect()
}

fn has_input(events: &[TerminalEngineEvent]) -> bool {
    events
        .iter()
        .any(|ev| matches!(ev, TerminalEngineEvent::Input { bytes, .. } if !bytes.is_empty()))
}

#[test]
fn u365d_mouse_tracking_links_open_without_leaking_mouse_bytes() -> TestResult {
    let terminal = make_terminal(80, 10, 2.0)?;
    let mut session = terminal.session();
    session.write(
        b"\x1b[?1003h\x1b[?1006h\
          plain roundup://todo/714?project=p ok\r\n\
          \x1b]8;;roundup://pad/Spec?project=p\x1b\\Open Spec\x1b]8;;\x1b\\  outside\r\n\
          see https://example.com/a now",
    );
    assert!(session.is_mouse_tracking());

    let roundup = click_cell(&mut session, 8, 0, 0)?;
    assert_eq!(
        links_of(&roundup),
        vec![PrintedLink::Url {
            url: "roundup://todo/714?project=p".to_owned(),
        }]
    );
    assert!(
        !has_input(&roundup),
        "link click in mouse-tracking mode must send zero PTY mouse bytes: {roundup:?}"
    );

    let osc8 = click_cell(&mut session, 4, 1, 0)?;
    assert_eq!(
        links_of(&osc8),
        vec![PrintedLink::Url {
            url: "roundup://pad/Spec?project=p".to_owned(),
        }]
    );
    assert!(!has_input(&osc8));

    let cmd_click = click_cell(&mut session, 8, 2, GHOSTTY_MODS_SUPER)?;
    assert_eq!(
        links_of(&cmd_click),
        vec![PrintedLink::Url {
            url: "https://example.com/a".to_owned(),
        }]
    );
    assert!(!has_input(&cmd_click));

    let ctrl_click = click_cell(&mut session, 8, 2, keys::GHOSTTY_MODS_CTRL)?;
    assert!(links_of(&ctrl_click).is_empty());
    assert!(has_input(&ctrl_click));

    let alt_click = click_cell(&mut session, 8, 2, keys::GHOSTTY_MODS_ALT)?;
    assert!(links_of(&alt_click).is_empty());
    assert!(has_input(&alt_click));

    let outside = click_cell(&mut session, 12, 1, 0)?;
    assert!(links_of(&outside).is_empty());
    assert!(
        has_input(&outside),
        "click outside a link must still reach mouse-tracking program"
    );

    let (x, y) = cell_center_px(&session, 8, 0);
    let wheel =
        session.handle_mouse_event(MouseAction::Press, Some(MouseButton::Four), 0, x, y, 1)?;
    assert!(links_of(&wheel).is_empty());
    assert!(has_input(&wheel));
    Ok(())
}

#[test]
fn u365_drag_double_click_cancel_and_hover_segments_track_output_and_scroll() -> TestResult {
    let terminal = make_terminal(60, 6, 2.0)?;
    let mut session = terminal.session();
    session.write(b"visit https://example.com/drag now\r\n");

    let (x0, y0) = cell_center_px(&session, 8, 0);
    let (x1, y1) = cell_center_px(&session, 16, 0);

    let press =
        session.handle_mouse_event(MouseAction::Press, Some(MouseButton::Left), 0, x0, y0, 1)?;
    assert!(links_of(&press).is_empty());
    let drag =
        session.handle_mouse_event(MouseAction::Motion, Some(MouseButton::Left), 0, x1, y1, 1)?;
    let _ = session.extend_selection(x1, y1);
    let release =
        session.handle_mouse_event(MouseAction::Release, Some(MouseButton::Left), 0, x1, y1, 1)?;
    assert!(links_of(&drag).is_empty());
    assert!(links_of(&release).is_empty());
    let _ = session.end_selection();

    let dbl_press =
        session.handle_mouse_event(MouseAction::Press, Some(MouseButton::Left), 0, x0, y0, 2)?;
    let _ = session.begin_selection(x0, y0, 2, 0);
    let dbl_up =
        session.handle_mouse_event(MouseAction::Release, Some(MouseButton::Left), 0, x0, y0, 2)?;
    assert!(links_of(&dbl_press).is_empty());
    assert!(links_of(&dbl_up).is_empty());
    let _ = session.end_selection();

    let _ =
        session.handle_mouse_event(MouseAction::Press, Some(MouseButton::Left), 0, x0, y0, 1)?;
    let _ = session.begin_selection(x0, y0, 1, 0);
    let _ = session.reset_pointer();
    let after_cancel =
        session.handle_mouse_event(MouseAction::Release, Some(MouseButton::Left), 0, x0, y0, 1)?;
    assert!(links_of(&after_cancel).is_empty());

    let hover_on = session.handle_mouse_event(MouseAction::Motion, None, 0, x0, y0, 0)?;
    assert!(
        hover_on.contains(&TerminalEngineEvent::HoverLink(Some(LinkHover {
            segments: vec![HoverSegment {
                row: 0,
                start_col: 6,
                end_col: 30,
            }],
        })))
    );
    let hover_same = session.handle_mouse_event(MouseAction::Motion, None, 0, x1, y1, 0)?;
    assert!(
        !hover_same
            .iter()
            .any(|ev| matches!(ev, TerminalEngineEvent::HoverLink(_)))
    );

    let clear = session.clear_hover();
    assert!(clear.contains(&TerminalEngineEvent::HoverLink(None)));

    let (row2_x, row2_y) = cell_center_px(&session, 4, 2);
    let _ = session.handle_mouse_event(MouseAction::Motion, None, 0, row2_x, row2_y, 0)?;
    session.write(b"line two\r\nnow https://example.com/live");
    let stationary = session.drain_events();
    assert!(
        stationary
            .iter()
            .any(|ev| matches!(ev, TerminalEngineEvent::HoverLink(Some(_))))
    );

    session.write(b"\x1b[?1003h\x1b[?1006h");
    let _ = session.drain_events();
    let (m0_x, m0_y) = cell_center_px(&session, 6, 2);
    let (m1_x, m1_y) = cell_center_px(&session, 14, 2);
    let mt_down = session.handle_mouse_event(
        MouseAction::Press,
        Some(MouseButton::Left),
        0,
        m0_x,
        m0_y,
        1,
    )?;
    let mt_drag = session.handle_mouse_event(
        MouseAction::Motion,
        Some(MouseButton::Left),
        0,
        m1_x,
        m1_y,
        1,
    )?;
    let mt_up = session.handle_mouse_event(
        MouseAction::Release,
        Some(MouseButton::Left),
        0,
        m1_x,
        m1_y,
        1,
    )?;
    assert!(!has_input(&mt_down) && !has_input(&mt_drag) && !has_input(&mt_up));
    assert!(links_of(&mt_up).is_empty());
    assert!(!session.selection().is_empty());
    Ok(())
}

#[test]
fn u365_soft_wrapped_links_open_from_continuation_rows() -> TestResult {
    let terminal = make_terminal(20, 6, 1.0)?;
    let mut session = terminal.session();
    session.write(b"https://example.com/a/very/long/wrapped/path");

    let expected = vec![PrintedLink::Url {
        url: "https://example.com/a/very/long/wrapped/path".to_owned(),
    }];
    assert_eq!(links_of(&click_cell(&mut session, 5, 0, 0)?), expected);
    assert_eq!(links_of(&click_cell(&mut session, 5, 1, 0)?), expected);
    assert_eq!(links_of(&click_cell(&mut session, 2, 2, 0)?), expected);
    assert!(links_of(&click_cell(&mut session, 10, 2, 0)?).is_empty());
    Ok(())
}

#[test]
fn u365_wide_emoji_and_combining_prefixes_keep_exact_link_columns() -> TestResult {
    let terminal = make_terminal(60, 4, 2.0)?;
    let mut session = terminal.session();
    session.write("界 https://example.com/w\r\n".as_bytes());
    session.write("🔗 src/a.ts:42\r\n".as_bytes());
    session.write("e\u{0301} https://example.com/c".as_bytes());

    assert!(links_of(&click_cell(&mut session, 2, 0, 0)?).is_empty());
    assert_eq!(
        links_of(&click_cell(&mut session, 3, 0, 0)?),
        vec![PrintedLink::Url {
            url: "https://example.com/w".to_owned(),
        }]
    );
    assert_eq!(
        links_of(&click_cell(&mut session, 23, 0, 0)?),
        vec![PrintedLink::Url {
            url: "https://example.com/w".to_owned(),
        }]
    );
    assert!(links_of(&click_cell(&mut session, 24, 0, 0)?).is_empty());

    assert!(links_of(&click_cell(&mut session, 2, 1, 0)?).is_empty());
    assert_eq!(
        links_of(&click_cell(&mut session, 3, 1, 0)?),
        vec![PrintedLink::Path {
            path: "src/a.ts".to_owned(),
            line: Some(42),
        }]
    );

    assert!(links_of(&click_cell(&mut session, 1, 2, 0)?).is_empty());
    assert_eq!(
        links_of(&click_cell(&mut session, 2, 2, 0)?),
        vec![PrintedLink::Url {
            url: "https://example.com/c".to_owned(),
        }]
    );
    Ok(())
}

#[test]
fn u365d_boxed_hard_wrapped_links_and_table_exclusions() -> TestResult {
    let terminal = make_terminal(40, 8, 1.0)?;
    let mut session = terminal.session();
    session.write(
        "│ see roundup://pad/Aa?x=1 │\r\n\
         │ &y=2 ok                  │\r\n\
         │ src/a.ts │ 1/2 │"
            .as_bytes(),
    );

    let expected = vec![PrintedLink::Url {
        url: "roundup://pad/Aa?x=1&y=2".to_owned(),
    }];
    assert_eq!(links_of(&click_cell(&mut session, 6, 0, 0)?), expected);
    assert_eq!(links_of(&click_cell(&mut session, 2, 1, 0)?), expected);
    assert!(links_of(&click_cell(&mut session, 0, 0, 0)?).is_empty());
    assert!(links_of(&click_cell(&mut session, 8, 1, 0)?).is_empty());

    assert_eq!(
        links_of(&click_cell(&mut session, 3, 2, 0)?),
        vec![PrintedLink::Path {
            path: "src/a.ts".to_owned(),
            line: None,
        }]
    );
    assert!(links_of(&click_cell(&mut session, 14, 2, 0)?).is_empty());
    Ok(())
}

#[test]
fn u365e_osc8_scheme_guard_blank_trim_cursor_jump_and_scrollback() -> TestResult {
    let terminal = make_terminal(50, 6, 1.5)?;
    let mut session = terminal.session();
    session.write(
        b"\x1b]8;;https://example.com/m\x1b\\  two words  \x1b]8;;\x1b\\\r\n\
          \x1b]8;;file:///etc/passwd\x1b\\https://example.com/fake\x1b]8;;\x1b\\\r\n\
          \x1b]8;;https://roundup://todo/714?project=p\x1b\\Todo\x1b]8;;\x1b\\\r\n\
          \x1b]8;;https://example.com/j\x1b\\\x1b[5;10Hhere\x1b]8;;\x1b\\",
    );

    assert!(links_of(&click_cell(&mut session, 0, 0, 0)?).is_empty());
    assert!(links_of(&click_cell(&mut session, 1, 0, 0)?).is_empty());
    assert_eq!(
        links_of(&click_cell(&mut session, 5, 0, 0)?),
        vec![PrintedLink::Url {
            url: "https://example.com/m".to_owned(),
        }]
    );
    assert!(links_of(&click_cell(&mut session, 11, 0, 0)?).is_empty());

    assert!(links_of(&click_cell(&mut session, 4, 1, 0)?).is_empty());

    assert_eq!(
        links_of(&click_cell(&mut session, 1, 2, 0)?),
        vec![PrintedLink::Url {
            url: "roundup://todo/714?project=p".to_owned(),
        }]
    );

    assert!(links_of(&click_cell(&mut session, 2, 3, 0)?).is_empty());
    assert!(links_of(&click_cell(&mut session, 5, 4, 0)?).is_empty());
    assert_eq!(
        links_of(&click_cell(&mut session, 10, 4, 0)?),
        vec![PrintedLink::Url {
            url: "https://example.com/j".to_owned(),
        }]
    );

    let scroll_terminal = make_terminal(60, 4, 2.0)?;
    let mut scroll_session = scroll_terminal.session();
    scroll_session.write(
        b"top https://example.com/scrolled\r\n\
          \x1b]8;;roundup://agent/632?project=p\x1b\\Agent\x1b]8;;\x1b\\\r\n",
    );
    for i in 0..10 {
        scroll_session.write(format!("filler line {i}\r\n").as_bytes());
    }
    let _ = scroll_session.scroll(-12);
    assert!(!scroll_session.is_at_bottom());

    assert_eq!(
        links_of(&click_cell(&mut scroll_session, 8, 0, 0)?),
        vec![PrintedLink::Url {
            url: "https://example.com/scrolled".to_owned(),
        }]
    );
    assert_eq!(
        links_of(&click_cell(&mut scroll_session, 2, 1, 0)?),
        vec![PrintedLink::Url {
            url: "roundup://agent/632?project=p".to_owned(),
        }]
    );
    Ok(())
}

fn hovers_of(events: &[TerminalEngineEvent]) -> Vec<Option<LinkHover>> {
    events
        .iter()
        .filter_map(|ev| match ev {
            TerminalEngineEvent::HoverLink(hover) => Some(hover.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn gt20_scroll_rehovers_link_under_stationary_pointer() -> TestResult {
    let terminal = make_terminal(60, 6, 2.0)?;
    let mut session = terminal.session();
    session.write(b"https://example.com/a\r\n");
    for _ in 0..20 {
        session.write(b"plain\r\n");
    }
    let _ = session.drain_events();

    let (x, y) = cell_center_px(&session, 4, 0);
    let moved = session.handle_mouse_event(MouseAction::Motion, None, 0, x, y, 0)?;
    assert!(hovers_of(&moved).is_empty());

    let up = hovers_of(&session.scroll(-100));
    assert_eq!(up.len(), 1);
    assert!(up[0].is_some());
    assert!(hovers_of(&session.scroll(-100)).is_empty());

    let place = session.scroll_place().ok_or("scroll place at top")?;

    assert_eq!(hovers_of(&session.scroll(1)), vec![None]);
    assert!(hovers_of(&session.scroll(1)).is_empty());

    let down = hovers_of(&session.scroll(-100));
    assert_eq!(down.len(), 1);
    assert!(down[0].is_some());

    assert_eq!(hovers_of(&session.scroll_to_bottom()), vec![None]);
    assert!(hovers_of(&session.scroll_to_bottom()).is_empty());

    let restored = hovers_of(&session.restore_scroll(&place));
    assert_eq!(restored.len(), 1);
    assert!(restored[0].is_some());
    assert!(hovers_of(&session.restore_scroll(&place)).is_empty());
    Ok(())
}
