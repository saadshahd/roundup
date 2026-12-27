use gpu_terminal_engine::{FontConfig, GpuTerminal, Size, SurfaceRect, default_theme_palette};

#[test]
fn gt61_a_shown_terminal_told_its_own_place_repaints_no_row()
-> Result<(), Box<dyn std::error::Error>> {
    let terminal = GpuTerminal::new_headless(
        Size { cols: 80, rows: 24 },
        FontConfig::default(),
        default_theme_palette(),
    )?;
    let place = SurfaceRect {
        x: 0.0,
        y: 0.0,
        width: 800.0,
        height: 500.0,
    };
    let size = terminal.drawing().set_rect(place, 2.0, true)?;
    terminal.session().write(b"kept row\r\n");
    terminal.drawing().render_frame()?;

    assert_eq!(terminal.drawing().set_rect(place, 2.0, true)?, size);
    let (again, _) = terminal.drawing().render_frame()?;
    assert_eq!((again.rows_shaped, again.rows_reused > 0), (0, true));

    let moved = SurfaceRect { x: 40.0, ..place };
    terminal.drawing().set_rect(moved, 2.0, true)?;
    let (moved, _) = terminal.drawing().render_frame()?;
    assert_eq!((moved.rows_shaped, moved.rows_reused > 0), (0, true));

    terminal.drawing().reconfigure();
    let (resynced, _) = terminal.drawing().render_frame()?;
    assert!(resynced.rows_shaped > 0);
    Ok(())
}
