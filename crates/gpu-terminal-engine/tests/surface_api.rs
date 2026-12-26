use std::collections::BTreeMap;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use gpu_terminal_engine::{
    Drawing, EditingKey, EngineError, FontConfig, GpuTerminal, GpuTerminalManager, KeyAction,
    MacKeyEvent, MouseAction, MouseButton, RenderError, Size, SurfaceRect, TerminalEngineEvent,
    default_theme_palette, keys,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn make_terminal(cols: u16, rows: u16) -> Result<GpuTerminal, EngineError> {
    GpuTerminal::new_headless(
        Size { cols, rows },
        FontConfig::default(),
        default_theme_palette(),
    )
}

#[test]
fn gt2_gt3_session_surface_rect_theme_font_and_pipelined_render() -> TestResult {
    let _attach_sig: fn(
        &mut Drawing<'static>,
        wgpu::Instance,
        wgpu::Surface<'static>,
        SurfaceRect,
        f64,
    ) -> Result<(), EngineError> = Drawing::attach_raw_surface;

    let manager = GpuTerminalManager::new();
    let _ = manager.create_headless(
        "s1",
        Size { cols: 40, rows: 12 },
        FontConfig::default(),
        default_theme_palette(),
    )?;
    let handle = manager.get("s1").ok_or("missing session")?;
    let fitted = handle.drawing().set_rect(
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
    handle.session().set_theme(theme);
    assert_eq!(handle.session().theme().bg.r, 12);

    let mut font = handle.session().font().clone();
    font.size_pt = 15.0;
    let metrics = handle.drawing().set_font(font)?;
    let session = handle.session();
    assert!(metrics.cell_width_px > 0.0);
    assert_eq!(session.cell_metrics().cell_width_px, metrics.cell_width_px);
    assert!((session.font().size_pt - 15.0).abs() < f32::EPSILON);

    drop(session);
    handle.session().write(b"hello surface");
    let (_stats, events) = handle.drawing().render_frame()?;
    let session = handle.session();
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

    drop(session);
    handle.drawing().detach_surface()?;
    Ok(())
}

#[test]
fn gt4_gt6_session_input_mouse_selection_scroll_and_paste() -> TestResult {
    let terminal = make_terminal(40, 6)?;
    let mut session = terminal.session();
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

    let metrics = session.cell_metrics();
    let y_px = metrics.cell_height_px * 0.5;
    let left = Some(MouseButton::Left);
    for (action, col) in [
        (MouseAction::Press, 1.5),
        (MouseAction::Motion, 6.5),
        (MouseAction::Release, 6.5),
    ] {
        let _ =
            session.handle_mouse_event(action, left, 0, metrics.cell_width_px * col, y_px, 1)?;
    }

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
fn u9272f_a_wheel_over_an_unfocused_alternate_screen_sends_its_bytes() -> TestResult {
    let terminal = make_terminal(40, 6)?;
    let mut session = terminal.session();
    session.write(b"\x1b[?1049h\x1b[?1000h\x1b[?1006h");
    let _ = session.drain_events();

    for (button, report) in [
        (MouseButton::Four, b"\x1b[<64;"),
        (MouseButton::Five, b"\x1b[<65;"),
    ] {
        let events =
            session.handle_mouse_event(MouseAction::Press, Some(button), 0, 10.0, 10.0, 1)?;
        assert!(
            events.iter().any(|ev| matches!(
                ev,
                TerminalEngineEvent::Input { bytes, user_input: false } if bytes.starts_with(report)
            )),
            "wheel {button:?} must reach the app without keyboard focus: {events:?}"
        );
    }

    let press = session.handle_mouse_event(
        MouseAction::Press,
        Some(MouseButton::Left),
        0,
        10.0,
        10.0,
        1,
    )?;
    assert!(press.iter().any(|ev| matches!(
        ev,
        TerminalEngineEvent::Input {
            user_input: true,
            ..
        }
    )));
    Ok(())
}

#[test]
fn gt5_gt7_session_turns_pictures_and_link_click() -> TestResult {
    let terminal = make_terminal(80, 10)?;
    let mut session = terminal.session();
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
    drop(session);
    let _ = terminal.drawing().set_rect(
        SurfaceRect {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 200.0,
        },
        1.0,
        true,
    )?;
    let mut session = terminal.session();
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

#[test]
fn gt3c_engine_calls_return_while_a_frame_draws() -> TestResult {
    let terminal = Arc::new(make_terminal(40, 8)?);
    let (held_tx, held_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let (answered_tx, answered_rx) = mpsc::channel();
    let terminal = &*terminal;
    thread::scope(|scope| -> TestResult {
        scope.spawn(move || {
            let _drawing = terminal.drawing();
            let _ = held_tx.send(());
            let _ = release_rx.recv();
        });
        held_rx.recv_timeout(Duration::from_secs(5))?;

        scope.spawn(move || {
            terminal.session().write(b"typed while a frame draws");
            let _ = answered_tx.send(terminal.session().frame().is_ok());
        });
        let engine_answered = answered_rx.recv_timeout(Duration::from_millis(100));
        let main_thread_gave_up = terminal
            .try_drawing_for(Duration::from_millis(16))
            .is_none();

        release_tx.send(())?;
        assert_eq!(engine_answered, Ok(true));
        assert!(main_thread_gave_up);
        Ok(())
    })
}

#[test]
fn u8892i_detaching_a_surface_allocates_no_viewport_size_target() -> TestResult {
    let terminal = make_terminal(40, 12)?;
    let fitted = terminal.drawing().set_rect(
        SurfaceRect {
            x: 0.0,
            y: 0.0,
            width: 640.0,
            height: 360.0,
        },
        2.0,
        true,
    )?;
    assert!(fitted.cols > 0);
    assert!(terminal.session().viewport_px().0 > 1);

    terminal.drawing().detach_surface()?;
    assert_eq!(terminal.session().viewport_px(), (1, 1));

    terminal.drawing().render_rgba()?;
    terminal.drawing().set_rect(
        SurfaceRect {
            x: 0.0,
            y: 0.0,
            width: 320.0,
            height: 180.0,
        },
        1.0,
        true,
    )?;
    assert_eq!(terminal.session().viewport_px(), (320, 180));
    Ok(())
}

#[test]
fn gt51_a_lost_device_or_surface_draws_the_same_screen_once_rebuilt() -> TestResult {
    let lose: [fn(&mut Drawing<'_>); 2] = [|d| d.force_device_loss(), |d| d.force_surface_loss()];
    for lose in lose {
        let terminal = make_terminal(20, 6)?;
        let rect = SurfaceRect {
            x: 0.0,
            y: 0.0,
            width: 240.0,
            height: 140.0,
        };
        terminal.drawing().set_rect(rect, 2.0, true)?;
        terminal.session().write("past\r\n".repeat(12).as_bytes());
        terminal
            .session()
            .write(b"one\r\ntwo \x1b_Ga=T,f=32,s=1,v=1,c=4,r=2;/wAA/w==\x1b\\\r\n$ unsent");
        let before = terminal.drawing().render_rgba()?;
        let grid = terminal.session().viewport_px();
        let kept = format!("{:?}", terminal.session().serialize());
        assert!(kept.contains("past"));

        lose(&mut terminal.drawing());
        let lost = terminal.drawing().render_frame();
        assert!(matches!(lost, Err(EngineError::Render(RenderError::Lost))));

        terminal.drawing().rebuild_headless()?;
        terminal.drawing().render_frame()?;
        assert_eq!(terminal.session().viewport_px(), grid);
        assert!(terminal.drawing().render_rgba()? == before);
        assert_eq!(format!("{:?}", terminal.session().serialize()), kept);
    }
    Ok(())
}

#[test]
fn gt51_a_fourth_rebuild_within_the_window_is_refused_until_retried() -> TestResult {
    let terminal = make_terminal(20, 6)?;
    let mut session = terminal.session();
    let granted = [(); 4].map(|()| session.claim_rebuild());
    assert_eq!(granted, [true, true, true, false]);

    session.forget_rebuilds();
    assert!(session.claim_rebuild());
    Ok(())
}
