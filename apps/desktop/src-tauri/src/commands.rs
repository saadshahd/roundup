//! The commands the webview invokes, and the handler that registers them.

use std::path::Path;

use contracts::Event;
use rpc::RpcError;
use serde_json::Value;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Emitter, Runtime, State};

#[cfg(feature = "idle-perf")]
use crate::idle;
use crate::{
    AppState, Listed, Project, alert, core_update, facts, feedback, fork, fork_app, launch, menu,
    menu_bar, open, paste, updater, updates::Updates,
};

pub(crate) fn invoke_handler<R: Runtime>()
-> impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static {
    let handler: fn(tauri::ipc::Invoke<R>) -> bool = tauri::generate_handler![
        launch::native_open,
        ask_removal,
        ask_question,
        projects,
        recent_projects,
        claude_binary,
        opencode_binary,
        gh_status,
        open_project,
        canonical_project_path,
        close_project,
        stop_stuck_daemon,
        exit_for_update,
        updates,
        check_updates,
        look_for_updates,
        install_update,
        earlier_versions,
        install_earlier_version,
        update_core,
        fork_branch,
        fork_colour,
        fork_make,
        fork_list,
        fork_rename,
        fork_recolour,
        rename_project,
        rpc,
        link_read,
        subscribe,
        action_serve,
        action_answer,
        terminal_output,
        terminal_output_consumed,
        terminal_output_stop,
        open_target,
        path_home,
        open_in_editor,
        list_editors,
        alert::state_alert,
        save_pasted_image,
        save_dropped_image,
        feedback::feedback_facts,
        menu_bar::set_menu_bar,
        menu::select_project_menu,
        menu::show_context_menu
    ];
    #[cfg(feature = "idle-perf")]
    let handler = idle::with_handler(handler);
    handler
}

#[tauri::command(async)]
fn recent_projects(state: State<'_, AppState>) -> Result<Vec<String>, RpcError> {
    state.recent_projects()
}

#[tauri::command]
async fn claude_binary<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
) -> Result<Option<facts::ClaudeBinary>, RpcError> {
    Ok(state.claude_binary(facts_changed(app)).await)
}

#[tauri::command]
async fn opencode_binary<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
) -> Result<Option<facts::OpencodeBinary>, RpcError> {
    Ok(state.opencode_binary(facts_changed(app)).await)
}

#[tauri::command]
async fn gh_status<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
) -> Result<Option<facts::GhStatus>, RpcError> {
    Ok(state.gh_status(facts_changed(app)).await)
}

fn facts_changed<R: Runtime>(app: AppHandle<R>) -> impl FnOnce() + Send + 'static {
    move || {
        if let Err(error) = app.emit(facts::FACTS_CHANGED, ()) {
            log::warn!(target: "roundup::shell", "report facts_changed: {error}");
        }
    }
}

#[tauri::command(async)]
fn projects(state: State<'_, AppState>) -> Result<Vec<Listed>, RpcError> {
    state.projects()
}

#[tauri::command]
async fn open_project<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    path: String,
) -> Result<Project, RpcError> {
    state.open_project(&app, Path::new(&path)).await
}

#[tauri::command]
async fn stop_stuck_daemon(state: State<'_, AppState>, path: String) -> Result<(), RpcError> {
    state.stop_stuck_daemon(Path::new(&path)).await
}

#[tauri::command(async)]
fn canonical_project_path(path: String) -> Result<String, RpcError> {
    Path::new(&path)
        .canonicalize()
        .map(|resolved| resolved.display().to_string())
        .map_err(|error| {
            RpcError::new(
                rpc::code::INVALID_PARAMS,
                format!("cannot resolve Project folder {path}: {error}"),
            )
        })
}

#[tauri::command(async)]
fn close_project(state: State<'_, AppState>, path: String) -> Result<(), RpcError> {
    state.close_project(&path)
}

/// S5981a: ends every Daemon without stopping its Agents, then exits the App.
#[tauri::command]
async fn exit_for_update<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
) -> Result<(), RpcError> {
    state.exit_for_update().await?;
    // After the answer: the exit tears the webview down, so the call would never return.
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        app.exit(0);
    });
    Ok(())
}

/// U7208d: the versions of roundup and herdr-core and which are ready.
#[tauri::command]
async fn updates<R: Runtime>(app: AppHandle<R>) -> Result<Updates, RpcError> {
    Ok(crate::updates::read(&app).await)
}

/// U7208g: reads both feeds now, as the hourly look does, and sends `updates-changed`.
#[tauri::command]
async fn check_updates<R: Runtime>(app: AppHandle<R>) -> Result<(), RpcError> {
    crate::updates::look(&app).await.map_err(|why| {
        crate::diagnostics::report("read the update feeds", &why);
        RpcError::new(rpc::code::INTERNAL, why)
    })
}

/// U7208h: sets whether the App looks for versions at launch and each hour.
#[tauri::command]
async fn look_for_updates<R: Runtime>(app: AppHandle<R>, on: bool) -> Result<(), RpcError> {
    crate::updates::set_on(&app, on).await;
    Ok(())
}

/// U7208b: installs the offered roundup update, leaves every Daemon, then relaunches.
#[tauri::command]
async fn install_update<R: Runtime>(app: AppHandle<R>) -> Result<(), RpcError> {
    updater::install(&app)
        .await
        .map_err(|why| RpcError::new(rpc::code::INTERNAL, why))
}

#[tauri::command]
async fn earlier_versions<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Vec<crate::earlier::Earlier>, RpcError> {
    crate::earlier::list(&app).await.map_err(|why| {
        crate::diagnostics::report("read the earlier versions", &why);
        RpcError::new(rpc::code::INTERNAL, why)
    })
}

#[tauri::command]
async fn install_earlier_version<R: Runtime>(
    app: AppHandle<R>,
    version: String,
) -> Result<(), RpcError> {
    crate::earlier::install(&app, &version)
        .await
        .map_err(|why| RpcError::new(rpc::code::INTERNAL, why))
}

/// U7208c: runs `herdr-core update`, then answers the facts with the version it left.
#[tauri::command]
async fn update_core<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
) -> Result<Updates, RpcError> {
    core_update::update(state.config())
        .await
        .map_err(|why| RpcError::new(rpc::code::INTERNAL, why))?;
    Ok(crate::updates::read(&app).await)
}

/// FS5979: the branch the live App's source checkout is on.
#[tauri::command]
async fn fork_branch() -> Result<String, RpcError> {
    agents::lane::unlaned()
        .joined(|| fork::branch(&fork::checkout()))
        .await
        .map_err(RpcError::internal)
}

/// U6044a: the colour of the Fork whose data folder the App runs on, read once at launch.
#[tauri::command]
fn fork_colour(identity: State<'_, fork_app::Identity>) -> Option<contracts::data::ForkColour> {
    identity.colour()
}

/// AI7152d, AI7152e: the Forks under `$ROUNDUP_HOME/forks` with the App each collides with.
#[tauri::command]
async fn fork_list() -> Result<Vec<contracts::identity::ForkListed>, RpcError> {
    let home = fork::home(|name| std::env::var_os(name))
        .ok_or_else(|| RpcError::internal("no home folder for the Fork"))?;
    agents::lane::unlaned()
        .joined(move || contracts::identity::listed(&home.join("forks")))
        .await
        .map_err(RpcError::internal)
}

/// AI7152e: rewrite one Fork's `fork.json` and remake its `.app`; its data is untouched.
async fn edit_fork(
    path: String,
    name: Option<String>,
    colour: Option<contracts::data::ForkColour>,
) -> Result<(), RpcError> {
    let home = fork::home(|name| std::env::var_os(name))
        .ok_or_else(|| RpcError::internal("no home folder for the Fork"))?;
    agents::lane::unlaned()
        .joined(move || {
            let forks = home.join("forks");
            let folder = std::path::PathBuf::from(path);
            let before = contracts::identity::edit(&forks, &folder, name.as_deref(), colour)
                .map_err(|message| RpcError::new(rpc::code::INVALID_PARAMS, message))?;
            if let Some(old) = fork_app::file_name(&before) {
                let _ = std::fs::remove_dir_all(folder.join(format!("{old}.app")));
            }
            // FA5980b: a failed remake leaves the rewritten `fork.json` and no bundle.
            if let Err(error) = std::env::current_exe()
                .map_err(|error| error.to_string())
                .and_then(|binary| fork_app::make(&folder, &binary))
            {
                log::warn!("remake the Fork's .app: {error}");
            }
            Ok(())
        })
        .await
        .map_err(RpcError::internal)?
}

/// AI7152e: the row's `Rename`.
#[tauri::command]
async fn fork_rename(path: String, name: String) -> Result<(), RpcError> {
    edit_fork(path, Some(name), None).await
}

/// AI7152e: the row's `Recolour`.
#[tauri::command]
async fn fork_recolour(path: String, colour: contracts::data::ForkColour) -> Result<(), RpcError> {
    edit_fork(path, None, Some(colour)).await
}

/// FS5979: makes the Fork with `data.fork` through an open Project's Daemon, then starts the branch's App on it.
#[tauri::command]
async fn fork_make(
    state: State<'_, AppState>,
    name: String,
    colour: contracts::data::ForkColour,
    projects: Vec<fork::Pick>,
) -> Result<(), RpcError> {
    fork::require_checkout(&fork::checkout())?;
    let home = fork::home(|name| std::env::var_os(name))
        .ok_or_else(|| RpcError::internal("no home folder for the Fork"))?;
    let live = state
        .projects()?
        .into_iter()
        .find(|listed| listed.running)
        .ok_or_else(|| RpcError::internal("open a Project to fork"))?;
    let first = projects
        .first()
        .map(|pick| pick.key.clone())
        .ok_or_else(|| RpcError::new(rpc::code::INVALID_PARAMS, "tick at least one Project"))?;
    let folder = fork::fork_path(&home, &name);
    let params = fork::params(name, colour, &projects, &folder)?;
    let reply = state
        .rpc(&live.path, "data.fork", serde_json::json!(params))
        .await?;
    serde_json::from_value::<contracts::data::ForkResult>(reply).map_err(RpcError::internal)?;
    // FA5980b: a failed make leaves no bundle and does not stop the Fork from opening plain.
    if let Err(error) = std::env::current_exe()
        .map_err(|error| error.to_string())
        .and_then(|binary| fork_app::make(&folder, &binary))
    {
        log::warn!("make the Fork's .app: {error}");
    }
    let checkout = fork::checkout();
    agents::lane::unlaned()
        .joined(move || fork::open(&checkout, &folder, &first))
        .await
        .map_err(RpcError::internal)?
}

#[tauri::command(async)]
fn rename_project(
    state: State<'_, AppState>,
    path: String,
    name: String,
    base: Option<String>,
) -> Result<Project, RpcError> {
    state.rename_project(&path, &name, base.as_deref())
}

/// LK6: another open Project's `link.read`, answered as an outside caller.
#[tauri::command]
async fn link_read(
    state: State<'_, AppState>,
    path: String,
    url: String,
) -> Result<Value, RpcError> {
    state.link_read(&path, &url).await
}

#[tauri::command]
async fn rpc(
    state: State<'_, AppState>,
    path: String,
    method: String,
    params: Value,
) -> Result<Value, RpcError> {
    state.rpc(&path, &method, params).await
}

#[tauri::command]
async fn subscribe(
    state: State<'_, AppState>,
    path: String,
    channel: Channel<Event>,
    params: Option<contracts::SubscribeParams>,
) -> Result<u64, RpcError> {
    state.subscribe(&path, channel, params).await
}

/// NA6: the webview answers the Daemon's relayed `action.list` and `action.run`.
#[tauri::command]
async fn action_serve(
    state: State<'_, AppState>,
    path: String,
    channel: Channel<serde_json::Value>,
    registration: String,
) -> Result<(), RpcError> {
    state.action_serve(&path, channel, registration).await
}

#[tauri::command]
async fn action_answer(
    state: State<'_, AppState>,
    path: String,
    line: serde_json::Value,
    registration: String,
) -> Result<(), RpcError> {
    state.action_answer(&path, &registration, line).await
}

/// X14: raw `ArrayBuffer` bodies of one Terminal's bytes, and JSON gaps, on one ordered channel.
#[tauri::command]
async fn terminal_output(
    state: State<'_, AppState>,
    path: String,
    id: String,
    channel: Channel<InvokeResponseBody>,
) -> Result<u64, RpcError> {
    state.terminal_output(&path, &id, channel).await
}

#[tauri::command]
fn terminal_output_consumed(state: State<'_, AppState>, path: String, id: String, offset: u64) {
    state.terminal_output_consumed(&path, &id, offset);
}

#[tauri::command]
fn terminal_output_stop(
    state: State<'_, AppState>,
    path: String,
    id: String,
) -> Result<(), RpcError> {
    state.terminal_output_stop(&path, &id)
}

#[tauri::command]
async fn open_target(target: open::Target, editor: Option<String>) -> Result<(), RpcError> {
    // LaunchServices discovery waits for the system, so it must not block the window's event loop.
    tauri::async_runtime::spawn_blocking(move || {
        open::launch(&open::check(target)?, editor.as_deref())
    })
    .await
    .map_err(|error| RpcError::new(rpc::code::INTERNAL, error.to_string()))?
}

#[tauri::command]
async fn path_home(homes: Vec<String>) -> Result<Option<String>, RpcError> {
    tauri::async_runtime::spawn_blocking(move || open::first_home(&homes))
        .await
        .map_err(|error| RpcError::new(rpc::code::INTERNAL, error.to_string()))
}

/// U6372a: the code editors of the Settings choice that are installed.
#[tauri::command]
async fn list_editors() -> Result<Vec<open::EditorChoice>, RpcError> {
    tauri::async_runtime::spawn_blocking(open::installed_editors)
        .await
        .map_err(|error| RpcError::new(rpc::code::INTERNAL, error.to_string()))
}

#[tauri::command]
async fn open_in_editor(
    path: String,
    line: Option<u32>,
    editor: Option<String>,
) -> Result<(), RpcError> {
    // LaunchServices discovery waits for the system, so it must not block the window's event loop.
    tauri::async_runtime::spawn_blocking(move || {
        open::open_in_editor(&path, line, editor.as_deref())
    })
    .await
    .map_err(|error| RpcError::new(rpc::code::INTERNAL, error.to_string()))?
}

/// The image's bytes are the request body and its media type the `type` header, so no byte list crosses as JSON.
#[tauri::command(async)]
fn save_pasted_image(request: tauri::ipc::Request<'_>) -> Result<String, RpcError> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err(RpcError::new(
            rpc::code::INVALID_PARAMS,
            "the image's bytes are the request body",
        ));
    };
    let media_type = request
        .headers()
        .get("type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();

    paste::save_in_cache(media_type, bytes).map(|path| path.display().to_string())
}

/// Copies a dropped image file into the pasted-image folder, since only this App may open a dragged screenshot thumbnail (U7659a).
#[tauri::command(async)]
fn save_dropped_image(path: String) -> Result<String, RpcError> {
    paste::save_dropped_in_cache(std::path::Path::new(&path)).map(|copy| copy.display().to_string())
}

/// The three removal answers have distinct authority; a native failure grants none.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemovalQuestion {
    title: String,
    message: String,
    this_label: String,
    all_label: String,
    cancel_label: String,
}

#[tauri::command]
async fn ask_removal<R: Runtime>(
    app: AppHandle<R>,
    question: RemovalQuestion,
) -> Result<String, RpcError> {
    #[cfg(target_vendor = "apple")]
    {
        let (send, receive) = tokio::sync::oneshot::channel();
        native::removal_alert(
            &app,
            question.title,
            question.message,
            [
                question.this_label,
                question.all_label,
                question.cancel_label,
            ],
            move |answer| {
                let _ = send.send(answer.to_owned());
            },
        )
        .map_err(|error| RpcError::new(rpc::code::INTERNAL, error.to_string()))?;
        receive
            .await
            .map_err(|error| RpcError::new(rpc::code::INTERNAL, error.to_string()))
    }
    #[cfg(not(target_vendor = "apple"))]
    {
        use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogResult};
        let (send, receive) = tokio::sync::oneshot::channel();
        let yes = question.this_label.clone();
        let no = question.all_label.clone();
        app.dialog()
            .message(question.message)
            .title(question.title)
            .buttons(MessageDialogButtons::YesNoCancelCustom(
                question.this_label,
                question.all_label,
                question.cancel_label,
            ))
            .show_with_result(move |result| {
                let answer = match result {
                    MessageDialogResult::Custom(label) if label == yes => "this",
                    MessageDialogResult::Custom(label) if label == no => "all",
                    _ => "cancel",
                };
                let _ = send.send(answer.to_owned());
            });
        receive
            .await
            .map_err(|error| RpcError::new(rpc::code::INTERNAL, error.to_string()))
    }
}

/// A native yes/no question; on macOS it carries AppKit's "Don't ask again" checkbox when `suppressible` names it.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct NativeQuestion {
    title: String,
    message: String,
    ok_label: String,
    cancel_label: String,
    #[cfg_attr(
        not(target_vendor = "apple"),
        expect(dead_code, reason = "only AppKit has the checkbox")
    )]
    suppressible: Option<String>,
}

#[derive(serde::Serialize)]
struct NativeAnswer {
    accepted: bool,
    suppressed: bool,
}

#[tauri::command]
async fn ask_question<R: Runtime>(
    app: AppHandle<R>,
    question: NativeQuestion,
) -> Result<NativeAnswer, RpcError> {
    let (send, receive) = tokio::sync::oneshot::channel();
    #[cfg(target_vendor = "apple")]
    native::question_alert(
        &app,
        question.title,
        question.message,
        [question.ok_label, question.cancel_label],
        question.suppressible,
        move |accepted, suppressed| {
            let _ = send.send(NativeAnswer {
                accepted,
                suppressed,
            });
        },
    )
    .map_err(|error| RpcError::new(rpc::code::INTERNAL, error.to_string()))?;
    #[cfg(not(target_vendor = "apple"))]
    {
        use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
        app.dialog()
            .message(question.message)
            .title(question.title)
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCancelCustom(
                question.ok_label,
                question.cancel_label,
            ))
            .show(move |accepted| {
                let _ = send.send(NativeAnswer {
                    accepted,
                    suppressed: false,
                });
            });
    }
    receive
        .await
        .map_err(|error| RpcError::new(rpc::code::INTERNAL, error.to_string()))
}
