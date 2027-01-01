use std::process::Command;

use objc2::{MainThreadOnly, define_class};
use objc2_app_kit::{NSBackingStoreType, NSWindowOcclusionState, NSWindowStyleMask};

use super::*;

const WIDTH_PX: u32 = 1372;
const HEIGHT_PX: u32 = 1116;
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

fn shown_in(
    window: &NSWindow,
    mtm: MainThreadMarker,
) -> (GpuSurfaceHost, gpu_renderer::GpuTerminalRenderer) {
    if let Some(content) = window.contentView() {
        content.setWantsLayer(true);
    }
    let rect = SurfaceRect {
        x: 0.0,
        y: 0.0,
        width: f64::from(WIDTH_PX) / 2.0,
        height: f64::from(HEIGHT_PX) / 2.0,
    };
    let host = GpuSurfaceHost::attach_to_window(window, None, rect, 2.0, None, mtm)
        .unwrap_or_else(|err| unreachable!("attach_to_window failed: {err}"));
    let (instance, surface) = host
        .create_wgpu_surface()
        .unwrap_or_else(|err| unreachable!("wgpu surface failed: {err}"));
    let renderer = gpu_renderer::GpuTerminalRenderer::new_with_surface(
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
    (host, renderer)
}

pub(crate) fn fp11555f_a_released_gpu_terminal_keeps_no_surface_of_its_size() {
    let Some(mtm) = MainThreadMarker::new() else {
        unreachable!("main-thread test harness");
    };
    assert!(
        std::env::var_os("ROUNDUP_ALLOW_WINDOW").is_some(),
        "opens a window on this desktop: run it in the Atlas helper with ROUNDUP_ALLOW_WINDOW=1"
    );
    let window = coverable_window(mtm);
    let (host, mut renderer) = shown_in(&window, mtm);
    let rect = host.last_rect.get();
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
    for covered in [true, false] {
        host.set_rect(rect, 2.0, true)
            .unwrap_or_else(|err| unreachable!("show failed: {err}"));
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
        std::thread::sleep(std::time::Duration::from_secs(3));
        let kept = surfaces_of_that_size();
        counted.send(()).ok();
        kept
    })
}

pub(crate) fn gt66_a_closed_gpu_terminal_keeps_no_layer() {
    let Some(mtm) = MainThreadMarker::new() else {
        unreachable!("main-thread test harness");
    };
    assert!(
        std::env::var_os("ROUNDUP_ALLOW_WINDOW").is_some(),
        "opens a window on this desktop: run it with ROUNDUP_ALLOW_WINDOW=1"
    );
    let window = coverable_window(mtm);
    window.makeKeyAndOrderFront(None);
    println!(
        "layer kept when the release is left uncommitted: {}",
        kept_after_close(&window, mtm, |release| release())
    );
    assert!(
        !kept_after_close(&window, mtm, |release| {
            GpuSurfaceHost::with_layer_transaction(release);
        }),
        "a closed Terminal's layer outlives it"
    );
}

fn kept_after_close(
    window: &NSWindow,
    mtm: MainThreadMarker,
    commit: impl FnOnce(&mut dyn FnMut()) + Send,
) -> bool {
    let (closed, wait_closed) = std::sync::mpsc::channel();
    let (counted, wait_counted) = std::sync::mpsc::channel::<()>();
    std::thread::scope(|scope| {
        let counted = counted;
        let layer = objc2::rc::autoreleasepool(|_| {
            let (host, mut renderer) = shown_in(window, mtm);
            let layer = objc2::rc::Weak::from_retained(&host.view.ivars().metal_layer);
            let frame =
                super::opacity_tests::opaque_layer_frame(gpu_renderer::Rgba::new(20, 24, 28, 255));
            for _ in 0..4 {
                GpuSurfaceHost::with_layer_transaction(|| renderer.render_to_surface(&frame))
                    .unwrap_or_else(|err| unreachable!("render failed: {err}"));
            }
            scope.spawn(move || {
                commit(&mut || renderer.release_drawables());
                drop(renderer);
                closed.send(()).ok();
                wait_counted.recv().ok();
            });
            wait_closed.recv().ok();
            GpuSurfaceHost::with_layer_transaction(|| {
                host.detach();
                drop(host);
            });
            layer
        });
        let kept = (0..20).all(|_| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            GpuSurfaceHost::with_layer_transaction(|| layer.load().is_some())
        });
        counted.send(()).ok();
        kept
    })
}

fn footprint_kib() -> u64 {
    let pid = std::process::id().to_string();
    let listed = Command::new("/usr/bin/footprint")
        .args(["--format", "bytes", &pid])
        .output()
        .unwrap_or_else(|err| unreachable!("footprint did not run: {err}"));
    String::from_utf8_lossy(&listed.stdout)
        .lines()
        .find_map(|line| line.trim().strip_prefix("phys_footprint:"))
        .and_then(|size| size.split_whitespace().next()?.parse::<u64>().ok())
        .unwrap_or_else(|| unreachable!("footprint names no phys_footprint"))
        / 1024
}

/// What 30 rounds of `part` leave behind, after 5 that fill the caches.
fn kept_kib_by(name: &str, mut part: impl FnMut()) -> u64 {
    const ROUNDS: u64 = 30;
    let mut rounds = |count| {
        for _ in 0..count {
            GpuSurfaceHost::with_layer_transaction(&mut part);
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    };
    rounds(5);
    let before = footprint_kib();
    rounds(ROUNDS);
    let kept = footprint_kib().saturating_sub(before) / ROUNDS;
    println!("{name}: {kept} KiB kept a round");
    kept
}

pub(crate) fn gt66_closed_gpu_terminals_give_back_their_memory() {
    let Some(mtm) = MainThreadMarker::new() else {
        unreachable!("main-thread test harness");
    };
    assert!(
        std::env::var_os("ROUNDUP_ALLOW_WINDOW").is_some(),
        "opens a window on this desktop: run it with ROUNDUP_ALLOW_WINDOW=1"
    );
    let window = coverable_window(mtm);
    window.makeKeyAndOrderFront(None);
    if let Some(content) = window.contentView() {
        content.setWantsLayer(true);
    }
    let rect = SurfaceRect {
        x: 0.0,
        y: 0.0,
        width: f64::from(WIDTH_PX) / 2.0,
        height: f64::from(HEIGHT_PX) / 2.0,
    };
    let gpu = gpu_renderer::SharedGpu::new(crate::gpu_surface::host::wgpu_instance);
    let font = || gpu_renderer::FontConfig {
        dpr: 2.0,
        ..gpu_renderer::FontConfig::default()
    };
    let frame = super::opacity_tests::opaque_layer_frame(gpu_renderer::Rgba::new(20, 24, 28, 255));
    let renderer = || {
        gpu_renderer::GpuTerminalRenderer::new_shared(&gpu, WIDTH_PX, HEIGHT_PX, font())
            .unwrap_or_else(|err| unreachable!("renderer failed: {err}"))
    };
    let host = || {
        GpuSurfaceHost::attach_to_window(&window, None, rect, 2.0, None, mtm)
            .unwrap_or_else(|err| unreachable!("attach_to_window failed: {err}"))
    };
    kept_kib_by("view", || drop(host()));
    kept_kib_by("renderer, never drawn", || drop(renderer()));
    kept_kib_by("renderer, drawn offscreen", || {
        renderer()
            .render_to_rgba(&frame)
            .map(drop)
            .unwrap_or_else(|err| unreachable!("render failed: {err}"));
    });
    let kept = kept_kib_by("Terminal, drawn on its layer", || {
        let host = host();
        let mut renderer = renderer();
        let (instance, surface) = host
            .create_wgpu_surface()
            .unwrap_or_else(|err| unreachable!("wgpu surface failed: {err}"));
        renderer
            .attach_surface(instance, surface, WIDTH_PX, HEIGHT_PX, 2.0)
            .unwrap_or_else(|err| unreachable!("attach failed: {err}"));
        for _ in 0..3 {
            renderer
                .render_to_surface(&frame)
                .unwrap_or_else(|err| unreachable!("render failed: {err}"));
        }
        renderer.release_drawables();
    });
    assert!(kept < 200, "each closed Terminal keeps {kept} KiB");
}
