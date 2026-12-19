use gpu_terminal_engine::{
    EngineError, FontConfig, GHOSTTY_MODS_SUPER, GpuTerminal, GpuTerminalManager, MouseAction,
    MouseButton, RenderError, Rgba, Size, SurfaceRect, TerminalEngineEvent, ThemePalette,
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

fn make_terminal(cols: u16, rows: u16) -> Result<Option<GpuTerminal>, EngineError> {
    match GpuTerminal::new_headless(Size { cols, rows }, FontConfig::default(), theme()) {
        Ok(terminal) => Ok(Some(terminal)),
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
    let Some(terminal) = make_terminal(40, 6)? else {
        return Ok(());
    };
    terminal
        .session()
        .write(b"$ cargo test\r\nok\r\nunrelated\r\n");
    terminal
        .session()
        .set_printed_commands(vec!["cargo test".to_owned()]);
    let found = terminal.session().play_lines();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].row, 0);
    assert_eq!(found[0].command, "cargo test");
    Ok(())
}

#[test]
fn gt11_frame_after_one_row_change_reuses_unchanged_rows() -> Result<(), Box<dyn std::error::Error>>
{
    let Some(terminal) = make_terminal(40, 10)? else {
        return Ok(());
    };
    for line in 0..10 {
        terminal
            .session()
            .write(format!("line {line}\r\n").as_bytes());
    }
    terminal.drawing().render_rgba()?;
    terminal.session().write(b"\x1b[1;1Hx");
    terminal.drawing().render_rgba()?;
    let stats = terminal.session().frame_stats();
    assert!(stats.rows_reused > 0, "{stats:?}");
    assert!(stats.rows_shaped < 10, "{stats:?}");
    Ok(())
}

#[test]
fn gt11_focus_and_mouse_reach_the_program_when_it_asks() -> Result<(), Box<dyn std::error::Error>> {
    let Some(terminal) = make_terminal(20, 4)? else {
        return Ok(());
    };
    terminal.session().set_focus(false);
    terminal.session().set_focus(true);
    assert!(inputs(terminal.session().drain_events()).is_empty());

    terminal
        .session()
        .write(b"\x1b[?1004h\x1b[?1000h\x1b[?1006h");
    terminal.session().drain_events();
    terminal.session().set_focus(false);
    terminal.session().set_focus(true);
    assert_eq!(
        inputs(terminal.session().drain_events()),
        vec![b"\x1b[O".to_vec(), b"\x1b[I".to_vec()]
    );

    assert!(terminal.session().mouse_input(
        MouseAction::Press,
        Some(MouseButton::Left),
        0,
        (1.0, 1.0)
    )?);
    assert_eq!(
        inputs(terminal.session().drain_events()),
        vec![b"\x1b[<0;1;1M".to_vec()]
    );
    assert!(!terminal.session().key_input(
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
        let Some(terminal) = make_terminal(80, 24)? else {
            return Ok(());
        };
        for line in 0..200 {
            terminal
                .session()
                .write(format!("terminal {index} line {line}\r\n").as_bytes());
        }
        manager.insert(format!("t{index}"), terminal)?;
    }
    assert_eq!(manager.len()?, 10);

    manager
        .get("t3")
        .ok_or("t3 missing")?
        .drawing()
        .resize(Size { cols: 40, rows: 24 })?;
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
    let Some(terminal) = make_terminal(40, 10)? else {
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
    terminal.drawing().set_rect(live, 2.0, true)?;
    for line in 0..8 {
        terminal
            .session()
            .write(format!("row {line}\r\n").as_bytes());
    }
    terminal.drawing().render_rgba()?;
    terminal.drawing().render_rgba()?;
    assert!(terminal.session().frame_stats().rows_reused > 0);

    terminal.drawing().set_rect(live, 2.0, false)?;
    terminal.drawing().set_rect(live, 2.0, true)?;
    terminal.drawing().render_rgba()?;
    let stats_after_show = terminal.session().frame_stats();
    assert_eq!(stats_after_show.rows_reused, 0);
    assert!(stats_after_show.rows_shaped > 0);

    terminal.drawing().render_rgba()?;
    assert!(terminal.session().frame_stats().rows_reused > 0);

    terminal.drawing().set_rect(zero, 2.0, true)?;
    terminal.drawing().set_rect(live, 2.0, true)?;
    terminal.drawing().render_rgba()?;
    let stats_after_zero_recovery = terminal.session().frame_stats();
    assert_eq!(stats_after_zero_recovery.rows_reused, 0);
    assert!(stats_after_zero_recovery.rows_shaped > 0);
    Ok(())
}

#[test]
fn gt11_dpr_change_and_forced_set_rect_recompute_grid_and_re_shape_rows()
-> Result<(), Box<dyn std::error::Error>> {
    let Some(terminal) = make_terminal(40, 10)? else {
        return Ok(());
    };
    let rect_2x = SurfaceRect {
        x: 0.0,
        y: 0.0,
        width: 400.0,
        height: 300.0,
    };
    let rect_1x_same_px = SurfaceRect {
        x: 0.0,
        y: 0.0,
        width: 800.0,
        height: 600.0,
    };

    let size_2x = terminal.drawing().set_rect(rect_2x, 2.0, true)?;
    for line in 0..8 {
        terminal
            .session()
            .write(format!("scale row {line}\r\n").as_bytes());
    }
    let (first_stats, _) = terminal.drawing().render_frame()?;
    assert!(first_stats.rows_shaped > 0);
    let (cached_stats, _) = terminal.drawing().render_frame()?;
    assert_eq!(cached_stats.rows_shaped, 0);
    assert!(cached_stats.rows_reused > 0);

    let size_1x = terminal.drawing().set_rect(rect_1x_same_px, 1.0, true)?;
    assert!(size_1x.cols > size_2x.cols && size_1x.rows > size_2x.rows);
    let (after_dpr_stats, _) = terminal.drawing().render_frame()?;
    assert_eq!(after_dpr_stats.rows_reused, 0);
    assert!(after_dpr_stats.rows_shaped > 0);

    let (cached_again, _) = terminal.drawing().render_frame()?;
    assert_eq!(cached_again.rows_shaped, 0);
    assert!(cached_again.rows_reused > 0);

    let size_same = terminal.drawing().set_rect(rect_1x_same_px, 1.0, true)?;
    assert_eq!(size_same, size_1x);
    let (after_resync_stats, _) = terminal.drawing().render_frame()?;
    assert_eq!(after_resync_stats.rows_reused, 0);
    assert!(after_resync_stats.rows_shaped > 0);
    Ok(())
}
