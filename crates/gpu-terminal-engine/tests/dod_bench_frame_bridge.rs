//! DOD bench: `cargo test -p gpu-terminal-engine --release --test dod_bench_frame_bridge -- --ignored --nocapture`.
use ghostty_vt::Terminal;
use gpu_terminal_engine::turns_ux::SemanticTurnTracker;
use gpu_terminal_engine::{EngineError, FrameBridge};
use std::time::Instant;

fn fill(term: &mut Terminal, rows: usize) {
    for i in 0..rows {
        let color = i % 7;
        term.vt_write(
            format!("\x1b[3{color}mline {i:04} the quick brown fox jumps over the lazy dog 0123456789 ░▒▓\x1b[0m\r\n")
                .as_bytes(),
        );
    }
}

fn bench(name: &str, mut step: impl FnMut(&mut Terminal, usize)) -> Result<(), EngineError> {
    let theme = gpu_renderer::ThemePalette::default();
    let tracker = SemanticTurnTracker::new();
    let mut term = Terminal::new(120, 40, Some(1000))?;
    let mut bridge = FrameBridge::new()?;
    fill(&mut term, 60);
    bridge.snapshot(&mut term, &theme, &tracker)?;
    let iterations = 3000usize;
    let mut total = std::time::Duration::ZERO;
    for i in 0..iterations {
        step(&mut term, i);
        let start = Instant::now();
        let snap = bridge.snapshot(&mut term, &theme, &tracker)?;
        total += start.elapsed();
        std::hint::black_box(&snap);
    }
    println!(
        "dod_bench frame_bridge {name}: {:.0} ns/snapshot",
        total.as_nanos() as f64 / iterations as f64
    );
    Ok(())
}

#[test]
#[ignore = "timing bench, run by hand"]
fn dod_bench_frame_bridge() -> Result<(), EngineError> {
    bench("typing_one_cell", |t, i| {
        t.vt_write(&[b'a' + u8::try_from(i % 26).unwrap_or(0)]);
    })?;
    bench("scroll_one_line", |t, i| {
        t.vt_write(format!("output line {i} the quick brown fox\r\n").as_bytes());
    })?;
    bench("idle_no_change", |_, _| {})
}
