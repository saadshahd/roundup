use std::collections::BTreeMap;

use gpu_terminal_engine::{
    EditingKey, EngineError, FontConfig, GpuTerminalManager, GpuTerminalSession, KeyAction,
    MacKeyEvent, MouseAction, MouseButton, Size, SurfaceRect, TerminalEngineEvent,
    default_theme_palette, keys,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn make_session(cols: u16, rows: u16) -> Result<GpuTerminalSession, EngineError> {
    GpuTerminalSession::new_headless(
        Size { cols, rows },
        FontConfig::default(),
        default_theme_palette(),
    )
}

#[test]
fn gt2_gt3_session_surface_rect_theme_font_and_pipelined_render() -> TestResult {
    let _attach_sig: fn(
        &mut GpuTerminalSession,
        wgpu::Instance,
        wgpu::Surface<'static>,
        SurfaceRect,
        f64,
    ) -> Result<(), EngineError> = GpuTerminalSession::attach_raw_surface;

    let manager = GpuTerminalManager::new();
    let _ = manager.create_headless(
        "s1",
        Size { cols: 40, rows: 12 },
        FontConfig::default(),
        default_theme_palette(),
    )?;
    let handle = manager.get("s1").ok_or("missing session")?;
    let mut session = handle.lock().map_err(|_| "poisoned")?;

    let fitted = session.set_rect(
        SurfaceRect {
            x: 0.0,
            y: 0.0,
            width: 640.0,
            height: 360.0,
        },
        2.0,
        true,
    )?;
    assert!(fitted.cols >= 20 && fitted.rows >= 5);

    let mut theme = default_theme_palette();
    theme.bg.r = 12;
    session.set_theme(theme);
    assert_eq!(session.theme().bg.r, 12);

    let mut font = session.font().clone();
    font.size_pt = 15.0;
    let metrics = session.set_font(font)?;
    assert!(metrics.cell_width_px > 0.0);
    assert_eq!(session.cell_metrics().cell_width_px, metrics.cell_width_px);
    assert!((session.font().size_pt - 15.0).abs() < f32::EPSILON);

    session.write(b"hello surface");
    let (_stats, events) = session.render_frame_pipelined()?;
    assert!(
        events
            .iter()
            .any(|ev| matches!(ev, TerminalEngineEvent::Frame))
    );
    assert!(
        events
            .iter()
            .any(|ev| matches!(ev, TerminalEngineEvent::Rows(_)))
    );

    let rows = session.view_rows();
    assert_eq!(rows.count, 12);
    assert!(rows.height > 0.0);
    let (_cx, _cy, cw, ch) = session.cursor_rect_css();
    assert!(cw > 0.0 && ch > 0.0);

    session.detach_surface()?;
    Ok(())
}

#[test]
fn gt4_gt6_session_input_mouse_selection_scroll_and_paste() -> TestResult {
    let mut session = make_session(40, 6)?;
    for idx in 0..20 {
        session.write(format!("row-{idx:02} hello world\r\n").as_bytes());
    }
    let _ = session.drain_events();

    assert!(session.is_at_bottom());
    let _ = session.scroll(-5);
    assert!(!session.is_at_bottom());
    let place = session.scroll_place().ok_or("missing scroll_place")?;
    let _ = session.scroll_to_bottom();
    assert!(session.is_at_bottom());
    let _ = session.restore_scroll(&place);
    assert!(!session.is_at_bottom());
    let _ = session.scroll_to_bottom();

    assert!(session.find("row-05", true));
    assert!(session.selection().contains("row-05"));

    let metrics = session.cell_metrics();
    let _ = session.begin_selection(metrics.cell_width_px * 1.5, metrics.cell_height_px * 0.5, 1);
    let _ = session.extend_selection(metrics.cell_width_px * 6.5, metrics.cell_height_px * 0.5);
    let _ = session.end_selection();

    let key_events = session.handle_key_event(
        KeyAction::Press,
        keys::GHOSTTY_KEY_A,
        0,
        Some("a"),
        Some('a' as u32),
    )?;
    assert!(key_events.iter().any(|ev| matches!(
        ev,
        TerminalEngineEvent::Input { bytes, user_input: true } if bytes == b"a"
    )));

    let mac_events = session.handle_mac_key(MacKeyEvent {
        key: EditingKey::Backspace,
        alt: true,
        meta: false,
        ctrl: false,
        shift: false,
        composing: false,
    });
    assert!(mac_events.iter().any(|ev| matches!(
        ev,
        TerminalEngineEvent::Input { bytes, user_input: true } if bytes == b"\x1b\x7f"
    )));

    let paste_events = session.paste("pasted")?;
    assert!(paste_events.iter().any(|ev| matches!(
        ev,
        TerminalEngineEvent::Input { bytes, user_input: true } if bytes == b"pasted"
    )));

    assert!(!session.is_mouse_tracking());
    session.write(b"\x1b[?1000h\x1b[?1006h");
    assert!(session.is_mouse_tracking());
    let mouse_events = session.handle_mouse_event(
        MouseAction::Press,
        Some(MouseButton::Left),
        0,
        10.0,
        10.0,
        1,
    )?;
    assert!(
        mouse_events
            .iter()
            .any(|ev| matches!(ev, TerminalEngineEvent::Input { .. }))
    );

    let reset_events = session.reset();
    assert!(!session.is_mouse_tracking());
    assert!(
        reset_events
            .iter()
            .any(|ev| matches!(ev, TerminalEngineEvent::Frame))
    );
    Ok(())
}

#[test]
fn gt5_gt7_session_turns_pictures_and_link_click() -> TestResult {
    let mut session = make_session(80, 10)?;
    session.write(b"\x1b]133;A\x07$ \x1b]133;B\x07echo ok\x1b]133;C\x07\r\nok\r\n\x1b]133;D;0\x07");
    let turns = session.turns();
    assert!(!turns.is_empty());
    let selected = session.select_turn(0, false);
    assert!(selected.is_some());
    assert!(session.selection().contains("echo ok"));

    let mut pics = BTreeMap::new();
    pics.insert("p1".to_owned(), "/tmp/shot.png".to_owned());
    session.set_pictures(Some(&pics));
    assert_eq!(session.resolve_picture_path("p1"), Some("/tmp/shot.png"));
    session.set_pictures(None);
    assert_eq!(session.resolve_picture_path("p1"), None);

    let _ = session.reset();
    session.write(b"header line\r\nvisit https://example.com/docs now");
    let _ = session.set_rect(
        SurfaceRect {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 200.0,
        },
        1.0,
        true,
    )?;
    let metrics = session.cell_metrics();
    let click_x = 6.0 + metrics.cell_width_px * 10.0;
    let click_y = 3.0 + metrics.cell_height_px * 1.5;
    let press_events = session.handle_mouse_event(
        MouseAction::Press,
        Some(MouseButton::Left),
        0,
        click_x,
        click_y,
        1,
    )?;
    assert!(
        !press_events
            .iter()
            .any(|ev| matches!(ev, TerminalEngineEvent::Link(_)))
    );
    let link_events = session.handle_mouse_event(
        MouseAction::Release,
        Some(MouseButton::Left),
        0,
        click_x,
        click_y,
        1,
    )?;
    assert!(
        link_events
            .iter()
            .any(|ev| matches!(ev, TerminalEngineEvent::Link(_)))
    );
    Ok(())
}
