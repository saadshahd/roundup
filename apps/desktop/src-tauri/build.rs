mod build_stamp;
#[path = "src/gpu_terminal_commands.rs"]
mod gpu_terminal_commands;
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
    if std::env::var_os("CARGO_FEATURE_GPU_TERMINAL").is_some() {
        libdir::emit(false, true);
    }
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .plugin(
                "capture-panel",
                tauri_build::InlinedPlugin::new().commands(&["control"]),
            )
            .plugin(
                "gpu-terminal",
                tauri_build::InlinedPlugin::new().commands(gpu_terminal_commands::COMMANDS),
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
            ),
    )?;
    Ok(())
}
