use gpu_terminal_engine::{
    FontConfig, GpuTerminalManager, Rgba, ScreenshotOptions, ScreenshotScope, Size, ThemePalette,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn palette(bg: u8, fg: u8) -> ThemePalette {
    let color = |v: u8| Rgba {
        r: v,
        g: v,
        b: v,
        a: 255,
    };
    ThemePalette {
        fg: color(fg),
        bg: color(bg),
        cursor: color(fg),
        selection_bg: color(128),
        selection_fg: None,
        ansi: [color(fg); 16],
    }
}

fn corner_pixel(png_bytes: &[u8]) -> Result<[u8; 3], Box<dyn std::error::Error>> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::ALPHA);
    let mut reader = decoder.read_info()?;
    let size = reader.output_buffer_size().ok_or("no png output size")?;
    let mut buf = vec![0u8; size];
    let info = reader.next_frame(&mut buf)?;
    let last = info.buffer_size().checked_sub(4).ok_or("empty png")?;
    let px: [u8; 3] = buf.get(last..last + 3).ok_or("short png")?.try_into()?;
    Ok(px)
}

#[test]
fn ta2_the_renderer_draws_the_next_frame_in_the_new_background() -> TestResult {
    let manager = GpuTerminalManager::new();
    manager.create_headless(
        "t1",
        Size { cols: 40, rows: 12 },
        FontConfig::default(),
        palette(250, 20),
    )?;
    let opts = ScreenshotOptions {
        scope: ScreenshotScope::Viewport,
        dpr: 1.0,
        max_height_px: None,
        include_gutter: false,
    };

    let light = manager.screenshot_png("t1", &opts)?;
    assert_eq!(corner_pixel(&light.png_bytes)?, [250, 250, 250]);

    manager.with_session("t1", |session| session.set_theme(palette(20, 230)))?;
    let dark = manager.screenshot_png("t1", &opts)?;
    assert_eq!(corner_pixel(&dark.png_bytes)?, [20, 20, 20]);
    Ok(())
}
