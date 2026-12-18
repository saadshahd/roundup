mod build_stamp;
#[cfg(feature = "gpu-terminal")]
#[path = "../../../crates/ghostty-vt-sys/build/libdir.rs"]
mod libdir;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::current_dir()?;
    for path in build_stamp::rerun_paths(&dir) {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    println!(
        "cargo:rustc-env=ROUNDUP_COMMIT={}",
        build_stamp::stamp(&dir)
    );
    #[cfg(feature = "gpu-terminal")]
    {
        if std::env::var("CARGO_CFG_TARGET_VENDOR").as_deref() == Ok("apple") {
            println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path/../Frameworks");
        }
        libdir::emit(false, true);
    }
    let attributes = tauri_build::Attributes::new()
        .plugin(
            "capture-panel",
            tauri_build::InlinedPlugin::new().commands(&["control"]),
        )
        .plugin(
            "window-bar",
            tauri_build::InlinedPlugin::new().commands(&[
                "webview_data_path",
                "native_material",
                "set_window_title",
                "drag_window",
                "zoom_window",
            ]),
        );
    #[cfg(feature = "gpu-terminal")]
    let attributes = attributes.plugin(
        "gpu-terminal",
        tauri_build::InlinedPlugin::new().commands(&[
            "gpu_terminal_attach",
            "gpu_terminal_set_rect",
            "gpu_terminal_detach",
            "gpu_terminal_write",
            "gpu_terminal_resize",
            "gpu_terminal_set_theme",
            "gpu_terminal_set_font",
            "gpu_terminal_focus",
            "gpu_terminal_mouse",
            "gpu_terminal_scroll",
            "gpu_terminal_scroll_to_bottom",
            "gpu_terminal_find",
            "gpu_terminal_selection",
            "gpu_terminal_serialize",
            "gpu_terminal_turns",
            "gpu_terminal_select_turn",
            "gpu_terminal_play_lines",
            "gpu_terminal_reset",
            "gpu_terminal_set_pictures",
            "gpu_terminal_paste",
            "gpu_terminal_scroll_place",
            "gpu_terminal_restore_scroll",
        ]),
    );
    tauri_build::try_build(attributes)?;
    Ok(())
}
