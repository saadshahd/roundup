use std::sync::Arc;

use gpu_terminal_engine::{
    EngineError, FontConfig, GpuTerminal, GpuTerminalManager, RenderError, ScreenshotOptions,
    ScreenshotScope, Size, default_theme_palette,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn open(manager: &GpuTerminalManager, id: &str, dpr: f32) -> Result<Arc<GpuTerminal>, EngineError> {
    let font = FontConfig {
        dpr,
        ..FontConfig::default()
    };
    let size = Size { cols: 20, rows: 4 };
    let terminal = manager.create_headless(id, size, font, default_theme_palette())?;
    terminal
        .session()
        .write(format!("{id} => ok\r\n$ ").as_bytes());
    Ok(terminal)
}

fn is_lost(terminal: &GpuTerminal) -> bool {
    let drawn = terminal.drawing().render_rgba();
    matches!(drawn, Err(EngineError::Render(RenderError::Lost)))
}

#[test]
fn gt72_one_lost_device_is_every_terminals_and_each_draws_again_after_one_rebuild() -> TestResult {
    let manager = GpuTerminalManager::new();
    let terminals = [
        open(&manager, "one", 1.0)?,
        open(&manager, "two", 2.0)?,
        open(&manager, "three", 1.0)?,
    ];
    let [one, two, _] = &terminals;
    let screens = || {
        terminals
            .iter()
            .map(|terminal| terminal.drawing().render_rgba())
            .collect::<Result<Vec<_>, _>>()
    };
    let before = screens()?;

    for _ in 0..2 {
        one.drawing().force_device_loss();
        assert!(terminals.iter().all(|terminal| is_lost(terminal)));

        for terminal in &terminals {
            terminal.drawing().rebuild_headless()?;
        }
        assert!(screens()? == before);
        assert!(screens()? == before);
    }

    let next = open(&manager, "next", 1.0)?;
    two.drawing().force_device_loss();
    assert!(is_lost(&next));
    Ok(())
}

#[test]
fn gt72_a_lost_surface_leaves_the_other_terminals_drawing() -> TestResult {
    let manager = GpuTerminalManager::new();
    let one = open(&manager, "one", 1.0)?;
    let two = open(&manager, "two", 1.0)?;
    let before = one.drawing().render_rgba()?;

    one.drawing().force_surface_loss();
    assert!(is_lost(&one));
    assert!(!is_lost(&two));

    one.drawing().rebuild_headless()?;
    assert!(one.drawing().render_rgba()? == before);
    assert!(!is_lost(&two));
    Ok(())
}

#[test]
fn gt72_a_screenshot_works_again_after_a_lost_device() -> TestResult {
    let manager = GpuTerminalManager::new();
    let terminal = open(&manager, "one", 1.0)?;
    let options = ScreenshotOptions {
        scope: ScreenshotScope::Viewport,
        dpr: 1.0,
        max_height_px: None,
        include_gutter: false,
    };
    let before = manager.screenshot_png("one", &options)?.png_bytes;

    terminal.drawing().force_device_loss();
    assert!(manager.screenshot_png("one", &options)?.png_bytes == before);
    assert!(is_lost(&terminal));
    terminal.drawing().rebuild_headless()?;
    assert!(!is_lost(&terminal));
    Ok(())
}
