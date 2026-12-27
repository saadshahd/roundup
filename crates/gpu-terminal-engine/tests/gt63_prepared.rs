use std::sync::atomic::{AtomicUsize, Ordering};

use gpu_terminal_engine::{FontConfig, GpuTerminalManager, Size, default_theme_palette};

static DEVICES: AtomicUsize = AtomicUsize::new(0);

fn counted() -> wgpu::Instance {
    DEVICES.fetch_add(1, Ordering::SeqCst);
    wgpu::Instance::default()
}

#[test]
fn gt63_the_first_terminal_draws_on_the_device_prepared_at_launch()
-> Result<(), Box<dyn std::error::Error>> {
    let manager = GpuTerminalManager::on_instance(counted);
    manager.prepare()?;
    assert_eq!(DEVICES.load(Ordering::SeqCst), 1);

    let size = Size { cols: 20, rows: 4 };
    let first =
        manager.create_headless("one", size, FontConfig::default(), default_theme_palette())?;
    first.session().write(b"ready");
    assert!(first.drawing().render_frame()?.0.glyph_instances > 0);
    assert_eq!(DEVICES.load(Ordering::SeqCst), 1);
    Ok(())
}
