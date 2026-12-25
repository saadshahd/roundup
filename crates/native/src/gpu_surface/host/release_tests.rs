use std::process::Command;

use super::tests::test_window;
use super::*;

const WIDTH_PX: u32 = 1372;
const HEIGHT_PX: u32 = 1116;

fn surfaces_of_that_size() -> usize {
    let pid = std::process::id().to_string();
    let listed = Command::new("/usr/bin/vmmap")
        .args(["-noCoalesce", &pid])
        .output()
        .unwrap_or_else(|err| unreachable!("vmmap did not run: {err}"));
    let size = format!("{WIDTH_PX}x{HEIGHT_PX}");
    String::from_utf8_lossy(&listed.stdout)
        .lines()
        .filter(|line| line.starts_with("IOSurface") && line.contains(&size))
        .count()
}

pub(crate) fn fp11555f_a_released_gpu_terminal_keeps_no_surface_of_its_size() {
    let Some(mtm) = MainThreadMarker::new() else {
        unreachable!("main-thread test harness");
    };
    let window = test_window(mtm, 900.0, 640.0);
    let rect = SurfaceRect {
        x: 0.0,
        y: 0.0,
        width: f64::from(WIDTH_PX) / 2.0,
        height: f64::from(HEIGHT_PX) / 2.0,
    };
    let host = GpuSurfaceHost::attach_to_window(&window, None, rect, 2.0, None, mtm)
        .unwrap_or_else(|err| unreachable!("attach_to_window failed: {err}"));
    let (instance, surface) = host
        .create_wgpu_surface()
        .unwrap_or_else(|err| unreachable!("wgpu surface failed: {err}"));
    let mut renderer = gpu_renderer::GpuTerminalRenderer::new_with_surface(
        instance,
        surface,
        WIDTH_PX,
        HEIGHT_PX,
        gpu_renderer::FontConfig {
            dpr: 2.0,
            ..gpu_renderer::FontConfig::default()
        },
    )
    .unwrap_or_else(|err| unreachable!("renderer failed: {err}"));
    let frame = super::opacity_tests::opaque_layer_frame(gpu_renderer::Rgba::new(20, 24, 28, 255));
    let mut draw = || {
        for _ in 0..4 {
            GpuSurfaceHost::with_layer_transaction(|| renderer.render_to_surface(&frame))
                .unwrap_or_else(|err| unreachable!("render failed: {err}"));
        }
    };
    draw();
    assert!(surfaces_of_that_size() > 0, "a drawn layer holds drawables");
    // On screen the window server holds the last shown drawable, which only a shown frame shows.
    window.makeKeyAndOrderFront(None);
    draw();

    host.set_rect(rect, 2.0, false)
        .unwrap_or_else(|err| unreachable!("hide failed: {err}"));
    // The App releases on a worker thread that lives on and has no run loop.
    let (released, wait_released) = std::sync::mpsc::channel();
    let (counted, wait_counted) = std::sync::mpsc::channel::<()>();
    std::thread::scope(|scope| {
        let counted = counted;
        scope.spawn(move || {
            renderer.release_drawables();
            released.send(()).ok();
            wait_counted.recv().ok();
        });
        wait_released.recv().ok();
        std::thread::sleep(std::time::Duration::from_secs(1));
        let kept = surfaces_of_that_size();
        counted.send(()).ok();
        assert_eq!(kept, 0, "a released layer keeps drawables");
    });
}
