//! DOD bench: `cargo test -p gpu-terminal-engine --release --test dod_bench_link_hover -- --ignored --nocapture`.
use gpu_terminal_engine::{
    EngineError, FontConfig, GpuTerminal, MouseAction, Size, SurfaceRect, default_theme_palette,
};
use std::time::Instant;

#[test]
#[ignore = "timing bench, run by hand"]
fn dod_bench_link_hover() -> Result<(), EngineError> {
    let (cols, rows) = (120u16, 40u16);
    let terminal = GpuTerminal::new_headless(
        Size { cols, rows },
        FontConfig::default(),
        default_theme_palette(),
    )?;
    let mut drawing = terminal.drawing();
    drawing.set_rect(
        SurfaceRect {
            x: 0.0,
            y: 0.0,
            width: f64::from(cols) * 12.0 + 32.0,
            height: f64::from(rows) * 24.0 + 32.0,
        },
        1.0,
        true,
    )?;
    drawing.resize(Size { cols, rows })?;
    drop(drawing);
    let mut session = terminal.session();
    for i in 0..60 {
        session.write(
            format!("line {i:03} see https://example.com/a/b/c?d={i} and src/lib.rs:{i} for the quick brown fox\r\n")
                .as_bytes(),
        );
    }
    let metrics = session.cell_metrics();
    let moves = 20_000usize;
    let start = Instant::now();
    for i in 0..moves {
        let col = (i * 7) % 100;
        let row = (i * 3) % 38;
        let x = 6.0 + (col as f32 + 0.5) * metrics.cell_width_px.round().max(1.0);
        let y = 3.0 + (row as f32 + 0.5) * metrics.cell_height_px.round().max(1.0);
        session.handle_mouse_event(MouseAction::Motion, None, 0, x, y, 0)?;
    }
    println!(
        "dod_bench link_hover: {:.0} ns/move",
        start.elapsed().as_nanos() as f64 / moves as f64
    );
    Ok(())
}
