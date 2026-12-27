use std::fmt::Write;

use gpu_terminal_engine::{
    FontConfig, GpuTerminal, MouseAction, Size, TerminalEngineEvent, default_theme_palette,
};

fn hovers(events: &[TerminalEngineEvent]) -> usize {
    events
        .iter()
        .filter(|event| matches!(event, TerminalEngineEvent::HoverLink(_)))
        .count()
}

#[test]
fn gt62_output_under_the_pointer_is_searched_for_a_link_once_a_frame()
-> Result<(), Box<dyn std::error::Error>> {
    let terminal = GpuTerminal::new_headless(
        Size { cols: 80, rows: 24 },
        FontConfig::default(),
        default_theme_palette(),
    )?;
    terminal.drawing().render_frame()?;
    let metrics = terminal.session().cell_metrics();
    let x = metrics.cell_width_px * 12.5;
    let y = metrics.cell_height_px * 0.8;
    terminal
        .session()
        .handle_mouse_event(MouseAction::Motion, None, 0, x, y, 0)?;

    for chunk in 0..6 {
        let mut text = String::from("\x1b[H\x1b[2K");
        if chunk % 2 == 0 {
            write!(text, "https://example.com/{chunk}/page")?;
        }
        terminal.session().write(text.as_bytes());
        assert_eq!(hovers(&terminal.session().drain_events()), 0);
    }
    terminal
        .session()
        .write(b"\x1b[H\x1b[2Khttps://example.com/last/page");

    let (_, events) = terminal.drawing().render_frame()?;
    assert_eq!(hovers(&events), 1);
    let (_, events) = terminal.drawing().render_frame()?;
    assert_eq!(hovers(&events), 0);
    Ok(())
}
