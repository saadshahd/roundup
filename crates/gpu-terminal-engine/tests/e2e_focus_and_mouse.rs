use std::sync::Mutex;

use gpu_terminal_engine::{
    FontConfig, GpuTerminalSession, MouseAction, MouseButton, SurfaceRect, TerminalEngineEvent,
    default_theme_palette,
};

static GPU_TEST_LOCK: Mutex<()> = Mutex::new(());

fn default_font() -> FontConfig {
    FontConfig {
        family: "Menlo".to_owned(),
        size_pt: 13.0,
        line_height: 1.35,
        letter_spacing: 0.0,
        weight: 400,
        dpr: 2.0,
    }
}

#[test]
fn e2e_focus_fast_path_restores_block_cursor_and_emits_mode_1004()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = GPU_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut session =
        GpuTerminalSession::new_headless(80, 24, default_font(), default_theme_palette())?;
    let _ = session.write(b"\x1b[?1004hhello");

    let _ = session.render_frame()?;
    assert_eq!(
        session.last_frame_snapshot().cursor.style,
        gpu_renderer::CursorStyle::Block
    );

    let initial_in = session.set_focus(true);
    assert!(initial_in.iter().any(|e| matches!(
        e,
        TerminalEngineEvent::Input {
            bytes,
            user_input: false
        } if bytes == b"\x1b[I"
    )));
    assert!(session.set_focus(true).is_empty());

    let out = session.set_focus(false);
    assert!(out.iter().any(|e| matches!(
        e,
        TerminalEngineEvent::Input {
            bytes,
            user_input: false
        } if bytes == b"\x1b[O"
    )));
    let _ = session.render_frame()?;
    assert_eq!(
        session.last_frame_snapshot().cursor.style,
        gpu_renderer::CursorStyle::Hollow
    );

    let back_in = session.set_focus(true);
    assert!(back_in.iter().any(|e| matches!(
        e,
        TerminalEngineEvent::Input {
            bytes,
            user_input: false
        } if bytes == b"\x1b[I"
    )));
    let _ = session.render_frame()?;
    assert_eq!(
        session.last_frame_snapshot().cursor.style,
        gpu_renderer::CursorStyle::Block
    );
    Ok(())
}

#[test]
fn e2e_set_rect_hidden_preserves_grid_and_mouse_padding_aligns_cells()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = GPU_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut session =
        GpuTerminalSession::new_headless(80, 24, default_font(), default_theme_palette())?;
    let initial_vp = session.viewport_px();
    let metrics = session.cell_metrics();

    let hidden_size = session.set_rect(
        SurfaceRect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        },
        2.0,
        false,
    )?;
    assert_eq!(
        hidden_size,
        gpu_terminal_engine::Size { cols: 80, rows: 24 }
    );
    assert_eq!(session.viewport_px(), initial_vp);

    let dpr = f64::from(metrics.dpr);
    let target_cols: u16 = 50;
    let target_rows: u16 = 15;
    let width_css = (f64::from(target_cols) * f64::from(metrics.cell_width_px) + 24.0) / dpr;
    let height_css = (f64::from(target_rows) * f64::from(metrics.cell_height_px) + 12.0) / dpr;
    let fitted = session.set_rect(
        SurfaceRect {
            x: 0.0,
            y: 0.0,
            width: width_css,
            height: height_css,
        },
        dpr,
        true,
    )?;
    assert_eq!(
        fitted,
        gpu_terminal_engine::Size {
            cols: target_cols,
            rows: target_rows
        }
    );

    let _ = session.write(b"\x1b[?1002h\x1b[?1006h");
    let cell_w = metrics.cell_width_px;
    let cell_h = metrics.cell_height_px;
    let press = session.handle_mouse_event(
        MouseAction::Press,
        Some(MouseButton::Left),
        0,
        12.0 + 2.5 * cell_w,
        6.0 + 1.5 * cell_h,
    )?;
    assert!(
        press.iter().any(|e| matches!(
            e,
            TerminalEngineEvent::Input { bytes, .. } if bytes == b"\x1b[<0;3;2M"
        )),
        "expected SGR press at (3,2), got {press:?}"
    );
    let drag = session.handle_mouse_event(
        MouseAction::Motion,
        Some(MouseButton::Left),
        0,
        12.0 + 4.5 * cell_w,
        6.0 + 1.5 * cell_h,
    )?;
    assert!(
        drag.iter().any(|e| matches!(
            e,
            TerminalEngineEvent::Input { bytes, .. } if bytes == b"\x1b[<32;5;2M"
        )),
        "expected SGR drag at (5,2), got {drag:?}"
    );

    let _ = session.write(b"\x1b[?1002l\x1b[?1006l\x1b[2J\x1b[Habcdef");
    let _ = session.begin_selection(12.0 + 0.2 * cell_w, 6.0 + 0.5 * cell_h, 1);
    let _ = session.extend_selection(12.0 + 0.6 * cell_w, 6.0 + 0.5 * cell_h);
    let _ = session.end_selection();
    assert_eq!(
        session.selection(),
        "",
        "single-click jitter inside one cell must not leave a 1-cell selection"
    );
    let _ = session.begin_selection(12.0 + 0.2 * cell_w, 6.0 + 0.5 * cell_h, 1);
    let _ = session.extend_selection(12.0 + 3.5 * cell_w, 6.0 + 0.5 * cell_h);
    let _ = session.end_selection();
    assert_eq!(session.selection(), "abcd");
    Ok(())
}
