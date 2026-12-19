//! Builds the App: plugins, managed state, menu and the setup that starts the Projects.

use std::path::{Path, PathBuf};

use rpc::RpcError;
use tauri::{AppHandle, Builder, Manager, Runtime};

#[cfg(feature = "gpu-terminal")]
use crate::gpu_terminal;
#[cfg(feature = "idle-perf")]
use crate::idle;
use crate::{
    AppState, Channel, Config, alert, commands, diagnostics, fork_app, launch, menu, menu_bar,
    navigation, updates, window,
};

/// Build with stderr feedback and an observable fatal exit. The native entry point additionally
/// presents dialogs through `build_with_feedback`; mock runtimes never open OS dialogs here.
pub fn build<R: Runtime>(
    builder: Builder<R>,
    config: Config,
    project_dir: Option<PathBuf>,
    exit: impl Fn(&AppHandle<R>, i32) + Send + Sync + 'static,
) -> Builder<R> {
    build_with_feedback(builder, config, project_dir, move |app, _, code| {
        if let Some(code) = code {
            exit(app, code);
        }
    })
}

pub(crate) fn build_with_feedback<R: Runtime>(
    builder: Builder<R>,
    config: Config,
    project_dir: Option<PathBuf>,
    feedback: impl Fn(&AppHandle<R>, String, Option<i32>) + Send + Sync + 'static,
) -> Builder<R> {
    let data_dir = config.data_dir.clone();
    let dev_port = config.dev_port.unwrap_or(navigation::DEFAULT_DEV_PORT);
    let channel = config.channel;
    let installed = channel.installed();
    let core_feed = config.core_feed.clone();
    let refusal = config.refusal.clone();
    let builder = builder.manage(std::sync::Mutex::new(launch::Delivery::default()));
    // CH7077e: only an installed build has a feed to read.
    let builder = if installed {
        builder.plugin(tauri_plugin_updater::Builder::new().build())
    } else {
        builder
    };
    #[cfg(target_os = "macos")]
    let builder = builder
        .plugin(launch::plugin())
        .plugin(tauri_plugin_deep_link::init());
    #[cfg(target_vendor = "apple")]
    let builder = native::register_capture(builder.plugin(native::plugin()));
    #[cfg(feature = "idle-perf")]
    let builder = builder.plugin(idle::plugin());
    #[cfg(feature = "gpu-terminal")]
    let builder = builder.plugin(gpu_terminal::plugin());
    builder
        .plugin(tauri_plugin_store::Builder::default().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_filter(|label| label == "main")
                .with_state_flags(
                    tauri_plugin_window_state::StateFlags::SIZE
                        | tauri_plugin_window_state::StateFlags::POSITION
                        | tauri_plugin_window_state::StateFlags::MAXIMIZED
                        | tauri_plugin_window_state::StateFlags::FULLSCREEN,
                )
                .build(),
        )
        .plugin(window::plugin())
        .plugin(navigation::plugin(dev_port))
        .manage(fork_app::Identity::of(config.data_dir.as_deref()))
        .manage(AppState::new(config))
        .manage(menu::Choice::default())
        .manage(menu::ProjectMenu::default())
        .manage(menu_bar::MenuBar::<R>::default())
        .menu(menu::app_menu)
        .on_menu_event(|app, event| crate::handle_menu_event(app, &event))
        .invoke_handler(commands::invoke_handler())
        .setup(move |app| {
            app.manage(std::sync::Arc::new(alert::Alerts::new(Box::new(
                alert::Plugin(app.handle().clone()),
            ))));
            log::info!(target: "roundup::shell", "start App {}", app.package_info().version);
            // CH7077a, CH7077c: a build that must open nothing says why before any Daemon starts.
            if let Some(refusal) = refusal.clone() {
                let message = diagnostics::report("open roundup", &refusal);
                feedback(app.handle(), message, Some(1));
                return Ok(());
            }
            show_fork(app, data_dir.as_deref(), channel);
            updates::watch(app.handle(), installed, core_feed);
            #[cfg(target_vendor = "apple")]
            native::project_menu_hints(app.handle(), Vec::new())?;
            let state = app.state::<AppState>();
            let initialized = app
                .path()
                .app_data_dir()
                .map_err(|error| {
                    RpcError::internal({
                        diagnostics::failure("locate App data folder", &error);
                        "App data folder unavailable".to_owned()
                    })
                })
                .and_then(|dir| {
                    // U5984q: a Dev Fork or `ROUNDUP_DATA_DIR` keeps the Daemon's pictures outside `$APPDATA`.
                    let pictures = data_dir.as_deref().unwrap_or(&dir).join("projects");
                    if let Err(error) = app.asset_protocol_scope().allow_directory(&pictures, true)
                    {
                        diagnostics::failure("allow picture folders", &error);
                    }
                    state.use_data_dir(dir)
                });
            if let Err(error) = initialized {
                let message = diagnostics::report("refuse Project preferences", &error.message);
                feedback(app.handle(), message, Some(1));
                return Ok(());
            }
            // Daemons answer on their own time (up to `ready_bound` each); the event loop must not wait.
            let restoring = match state.begin_restore(app.handle()) {
                Ok(restoring) => restoring,
                Err(error) => {
                    let message =
                        diagnostics::report("restore Project preferences", &error.message);
                    feedback(app.handle(), message, Some(1));
                    return Ok(());
                }
            };
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let state = handle.state::<AppState>();
                if let Err(error) = state
                    .finish_restore(restoring, |message| feedback(&handle, message, None))
                    .await
                {
                    let message =
                        diagnostics::report("restore Project preferences", &error.message);
                    feedback(&handle, message, Some(1));
                    return;
                }
                let Some(project_dir) = project_dir else {
                    return;
                };
                if let Err(err) = state.open_project(&handle, &project_dir).await {
                    let message = state
                        .report_project_failure("open startup Project", &project_dir, &err)
                        .unwrap_or_else(|failed| {
                            diagnostics::report("open startup Project", &failed.message)
                        });
                    feedback(&handle, message, Some(1));
                    return;
                }
                launch::deliver(
                    &handle,
                    launch::NativeOpen::Project {
                        path: project_dir.to_string_lossy().into_owned(),
                    },
                );
            });
            Ok(())
        })
}

/// FA5980c, FA5980d: a Fork App sets its own Dock icon and window title; the live App sets neither.
fn show_fork<R: Runtime>(app: &mut tauri::App<R>, data_dir: Option<&Path>, channel: Channel) {
    let identity = app.state::<fork_app::Identity>();
    let fork = identity.0.clone();
    if let Some(window) = app.get_webview_window("main") {
        let title = match &fork {
            Some(fork) => fork_app::window_title(Some(&fork.name), channel.identity().app),
            None => channel.identity().app.to_owned(),
        };
        let _ = window.set_title(&title);
    }
    #[cfg(not(target_vendor = "apple"))]
    let _ = data_dir;
    #[cfg(target_vendor = "apple")]
    show_dock_icon(
        app.handle(),
        data_dir.filter(|_| fork.is_some()).map(Path::to_path_buf),
        channel,
    );
}

/// AI7152a: the Dev/Source plate, else the Fork's icon; rendered off the main thread so Ready never waits.
#[cfg(target_vendor = "apple")]
fn show_dock_icon<R: Runtime>(app: &AppHandle<R>, fork_folder: Option<PathBuf>, channel: Channel) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let image = match channel.dock_colour() {
            Some(colour) => fork_app::channel_icon(colour),
            None => fork_folder.as_deref().and_then(fork_app::fork_icon),
        };
        let Some(png) = image.and_then(|image| fork_app::png(&image)) else {
            return;
        };
        if let Err(error) = app.run_on_main_thread(move || native::set_application_icon(&png)) {
            diagnostics::failure("set Dock icon", &error);
        }
    });
}
