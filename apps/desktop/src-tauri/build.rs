mod build_stamp;
#[cfg(feature = "gpu-terminal")]
#[path = "../../../crates/ghostty-vt-sys/build/libdir.rs"]
mod libdir;
#[cfg(feature = "gpu-terminal")]
#[path = "src/gpu_terminal/command_list.rs"]
#[macro_use]
mod command_list;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::current_dir()?;
    for path in build_stamp::rerun_paths(&dir) {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    println!(
        "cargo:rustc-env=ROUNDUP_COMMIT={}",
        build_stamp::stamp(&dir, 12)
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
        tauri_build::InlinedPlugin::new().commands(command_list::COMMANDS),
    );
    tauri_build::try_build(attributes)?;
    Ok(())
}
