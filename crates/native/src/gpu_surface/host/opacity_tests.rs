use objc2_app_kit::NSVisualEffectView;

use super::tests::test_window;
use super::*;

pub(super) fn opaque_layer_frame(bg: gpu_renderer::Rgba) -> gpu_renderer::FrameSnapshot {
    let theme = gpu_renderer::ThemePalette {
        bg,
        ..gpu_renderer::ThemePalette::default()
    };
    gpu_renderer::FrameSnapshot {
        cols: 20,
        rows: 5,
        dirty: true,
        cursor: gpu_renderer::CursorState {
            col: 0,
            row: 0,
            style: gpu_renderer::CursorStyle::Block,
            visible: true,
            color: theme.cursor,
        },
        theme,
        rows_data: Vec::new(),
        images: Vec::new(),
        placements: Vec::new(),
        gutter_marks: Vec::new(),
    }
}

pub(crate) fn gt3_window_focus_resync_keeps_an_opaque_terminal_layer_opaque() {
    let Some(mtm) = MainThreadMarker::new() else {
        unreachable!("main-thread test harness");
    };
    let window = test_window(mtm, 900.0, 640.0);
    let Some(content) = window.contentView() else {
        unreachable!("NSWindow always has a contentView");
    };
    let vibrancy = NSVisualEffectView::new(mtm);
    vibrancy.setFrame(content.bounds());
    content.addSubview(&vibrancy);
    let fake_webview = NSView::new(mtm);
    fake_webview.setFrame(content.bounds());
    content.addSubview(&fake_webview);

    let rect = SurfaceRect {
        x: 200.0,
        y: 40.0,
        width: 680.0,
        height: 560.0,
    };
    let host = GpuSurfaceHost::attach_to_window(&window, Some(&fake_webview), rect, 2.0, None, mtm)
        .unwrap_or_else(|err| unreachable!("attach_to_window failed: {err}"));
    let (instance, surface) = host
        .create_wgpu_surface()
        .unwrap_or_else(|err| unreachable!("wgpu surface failed: {err}"));
    let mut renderer = gpu_renderer::GpuTerminalRenderer::new_with_surface(
        instance,
        surface,
        1360,
        1120,
        gpu_renderer::FontConfig {
            dpr: 2.0,
            ..gpu_renderer::FontConfig::default()
        },
    )
    .unwrap_or_else(|err| unreachable!("renderer failed: {err}"));
    let layer = &host.view.ivars().metal_layer;
    let opaque_bg = gpu_renderer::Rgba::new(20, 24, 28, 255);
    let frame = opaque_layer_frame(opaque_bg);
    host.set_background(Rgba {
        r: 20,
        g: 24,
        b: 28,
        a: 255,
    });
    let draw = |renderer: &mut gpu_renderer::GpuTerminalRenderer,
                frame: &gpu_renderer::FrameSnapshot| {
        GpuSurfaceHost::with_layer_transaction(|| renderer.render_to_surface(frame))
            .unwrap_or_else(|err| unreachable!("render failed: {err}"));
    };
    draw(&mut renderer, &frame);
    assert!(layer.isOpaque(), "an opaque terminal draws an opaque layer");

    if let Err(err) = host.resync_for_window(None) {
        unreachable!("resync_for_window failed: {err}");
    }
    renderer.reconfigure_surface();
    draw(&mut renderer, &frame);
    assert!(
        layer.isOpaque(),
        "a focus resync must leave the layer opaque, or its edges blend with the vibrancy behind it"
    );

    let translucent_bg = gpu_renderer::Rgba::new(20, 24, 28, 180);
    host.set_background(Rgba {
        r: 20,
        g: 24,
        b: 28,
        a: 180,
    });
    draw(&mut renderer, &opaque_layer_frame(translucent_bg));
    renderer.reconfigure_surface();
    assert!(
        !layer.isOpaque(),
        "a translucent terminal keeps a translucent layer across a reconfigure"
    );
}
