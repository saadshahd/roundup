use gpu_terminal_engine::{
    EngineError, FontConfig, GHOSTTY_MODS_SUPER, GpuTerminalManager, GpuTerminalSession,
    MouseAction, MouseButton, RenderError, Rgba, Size, SurfaceRect, TerminalEngineEvent,
    ThemePalette,
};

fn theme() -> ThemePalette {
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

fn session(cols: u16, rows: u16) -> Result<Option<GpuTerminalSession>, EngineError> {
    match GpuTerminalSession::new_headless(Size { cols, rows }, FontConfig::default(), theme()) {
        Ok(session) => Ok(Some(session)),
        Err(EngineError::Render(RenderError::AdapterUnavailable(_))) => Ok(None),
        Err(error) => Err(error),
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
fn gt7_play_lines_mark_printed_commands_in_the_viewport() -> Result<(), Box<dyn std::error::Error>>
{
    let Some(mut session) = session(40, 6)? else {
        return Ok(());
    };
    session.write(b"$ cargo test\r\nok\r\nunrelated\r\n");
    session.set_printed_commands(vec!["cargo test".to_owned()]);
    let found = session.play_lines();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].row, 0);
    assert_eq!(found[0].command, "cargo test");
    Ok(())
}

#[test]
fn gt11_frame_after_one_row_change_reuses_unchanged_rows() -> Result<(), Box<dyn std::error::Error>>
{
    let Some(mut session) = session(40, 10)? else {
        return Ok(());
    };
    for line in 0..10 {
        session.write(format!("line {line}\r\n").as_bytes());
    }
    session.render_rgba()?;
    session.write(b"\x1b[1;1Hx");
    session.render_rgba()?;
    let stats = session.frame_stats();
    assert!(stats.rows_reused > 0, "{stats:?}");
    assert!(stats.rows_shaped < 10, "{stats:?}");
    Ok(())
}

#[test]
fn gt11_focus_and_mouse_reach_the_program_when_it_asks() -> Result<(), Box<dyn std::error::Error>> {
    let Some(mut session) = session(20, 4)? else {
        return Ok(());
    };
    session.set_focus(false);
    session.set_focus(true);
    assert!(inputs(session.drain_events()).is_empty());

    session.write(b"\x1b[?1004h\x1b[?1000h\x1b[?1006h");
    session.drain_events();
    session.set_focus(false);
    session.set_focus(true);
    assert_eq!(
        inputs(session.drain_events()),
        vec![b"\x1b[O".to_vec(), b"\x1b[I".to_vec()]
    );

    assert!(session.mouse_input(MouseAction::Press, Some(MouseButton::Left), 0, (1.0, 1.0))?);
    assert_eq!(
        inputs(session.drain_events()),
        vec![b"\x1b[<0;1;1M".to_vec()]
    );
    assert!(!session.key_input(
        gpu_terminal_engine::keys::GHOSTTY_KEY_F,
        GHOSTTY_MODS_SUPER,
        gpu_terminal_engine::KeyAction::Press,
        None
    )?);
    Ok(())
}

#[test]
fn gt12_manager_holds_ten_filled_sessions_and_reflows_on_resize()
-> Result<(), Box<dyn std::error::Error>> {
    let manager = GpuTerminalManager::new();
    for index in 0..10 {
        let Some(mut session) = session(80, 24)? else {
            return Ok(());
        };
        for line in 0..200 {
            session.write(format!("terminal {index} line {line}\r\n").as_bytes());
        }
        manager.insert(format!("t{index}"), session)?;
    }
    assert_eq!(manager.len()?, 10);

    manager.with_session("t3", |session| session.resize(Size { cols: 40, rows: 24 }))??;
    let size = manager.with_session("t3", |session| session.size())?;
    assert_eq!(size, Size { cols: 40, rows: 24 });
    let text = manager.with_session("t3", |session| session.serialize().data)?;
    assert!(text.contains("terminal 3 line 199"));

    assert!(manager.remove("t3")?);
    assert!(matches!(
        manager.with_session("t3", |_| ()),
        Err(EngineError::NotFound(_))
    ));
    assert!(!manager.is_empty()?);
    assert_eq!(manager.len()?, 9);
    Ok(())
}

#[test]
fn gt3_hidden_to_visible_set_rect_invalidates_bridge_for_full_repaint()
-> Result<(), Box<dyn std::error::Error>> {
    let Some(mut session) = session(40, 10)? else {
        return Ok(());
    };
    let live = SurfaceRect {
        x: 0.0,
        y: 0.0,
        width: 500.0,
        height: 300.0,
    };
    let zero = SurfaceRect {
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
    };
    session.set_rect(live, 2.0, true)?;
    for line in 0..8 {
        session.write(format!("row {line}\r\n").as_bytes());
    }
    session.render_rgba()?;
    session.render_rgba()?;
    assert!(session.frame_stats().rows_reused > 0);

    session.set_rect(live, 2.0, false)?;
    session.set_rect(live, 2.0, true)?;
    session.render_rgba()?;
    let stats_after_show = session.frame_stats();
    assert_eq!(stats_after_show.rows_reused, 0);
    assert!(stats_after_show.rows_shaped > 0);

    session.render_rgba()?;
    assert!(session.frame_stats().rows_reused > 0);

    session.set_rect(zero, 2.0, true)?;
    session.set_rect(live, 2.0, true)?;
    session.render_rgba()?;
    let stats_after_zero_recovery = session.frame_stats();
    assert_eq!(stats_after_zero_recovery.rows_reused, 0);
    assert!(stats_after_zero_recovery.rows_shaped > 0);
    Ok(())
}
