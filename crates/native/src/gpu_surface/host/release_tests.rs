use std::process::Command;

use objc2::{MainThreadOnly, define_class};
use objc2_app_kit::{NSBackingStoreType, NSWindowOcclusionState, NSWindowStyleMask};

use super::*;

const WIDTH_PX: u32 = 1372;
const HEIGHT_PX: u32 = 1116;

// A login that composites nothing reports no window as visible, so the test says which it is.
define_class!(
    #[unsafe(super(NSWindow))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Cell<bool>]
    struct CoverableWindow;

    impl CoverableWindow {
        #[unsafe(method(occlusionState))]
        fn occlusion(&self) -> NSWindowOcclusionState {
            if self.ivars().get() {
                NSWindowOcclusionState::empty()
            } else {
                NSWindowOcclusionState::Visible
            }
        }
    }
);

fn coverable_window(mtm: MainThreadMarker) -> Retained<CoverableWindow> {
    let this = CoverableWindow::alloc(mtm).set_ivars(Cell::new(false));
    // SAFETY: the designated NSWindow initializer, on the main thread.
    let window: Retained<CoverableWindow> = unsafe {
        msg_send![
            super(this),
            initWithContentRect: NSRect::new(NSPoint::new(100.0, 200.0), NSSize::new(900.0, 640.0)),
            styleMask: NSWindowStyleMask::Titled,
            backing: NSBackingStoreType::Buffered,
            defer: false
        ]
    };
    // SAFETY: the test owns the window and releases it at scope exit.
    unsafe { window.setReleasedWhenClosed(false) };
    window
}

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
    let window = coverable_window(mtm);
    // The App's window is layer-backed, which is how wgpu finds it from the Terminal's layer.
    if let Some(content) = window.contentView() {
        content.setWantsLayer(true);
    }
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
    let draw = |renderer: &mut gpu_renderer::GpuTerminalRenderer| {
        GpuSurfaceHost::with_layer_transaction(|| renderer.render_to_surface(&frame))
    };
    let show = |renderer: &mut gpu_renderer::GpuTerminalRenderer| {
        for _ in 0..4 {
            draw(renderer).unwrap_or_else(|err| unreachable!("render failed: {err}"));
        }
    };
    show(&mut renderer);
    assert!(surfaces_of_that_size() > 0, "a drawn layer holds drawables");
    // Covered first: a drawable skipped there stays for the whole test.
    for covered in [true, false] {
        host.set_rect(rect, 2.0, true)
            .unwrap_or_else(|err| unreachable!("show failed: {err}"));
        // On screen the window server holds the last shown drawable, which only a shown frame shows.
        window.ivars().set(false);
        window.makeKeyAndOrderFront(None);
        show(&mut renderer);
        if covered {
            window.ivars().set(true);
            draw(&mut renderer).unwrap_or_else(|err| unreachable!("render failed: {err}"));
            assert!(
                renderer.last_present_skipped(),
                "a covered window draws nothing"
            );
        }
        host.set_rect(rect, 2.0, false)
            .unwrap_or_else(|err| unreachable!("hide failed: {err}"));
        assert_eq!(
            kept_after_release(&mut renderer),
            0,
            "a released layer keeps drawables, covered: {covered}"
        );
    }
}

/// Releases on a worker thread that lives on and has no run loop, as the App does.
fn kept_after_release(renderer: &mut gpu_renderer::GpuTerminalRenderer) -> usize {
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
        kept
    })
}
