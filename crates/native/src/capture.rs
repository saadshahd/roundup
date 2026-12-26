use std::sync::mpsc;

use crate::Error;
use tauri::{
    AppHandle, LogicalPosition, Manager, Monitor, PhysicalPosition, Runtime, WebviewUrl,
    WebviewWindowBuilder,
};
use tauri_nspanel::{ManagerExt, WebviewWindowExt};
use tauri_plugin_positioner::{Position, WindowExt};

tauri_nspanel::tauri_panel! {
    panel!(NativeCapturePanel {
        config: {
            can_become_key_window: true,
            can_become_main_window: false
        }
    })
}

const LABEL: &str = "todo-capture";

#[derive(Debug)]
pub struct CapturePanelState {
    pub visible: bool,
    pub can_become_main: bool,
}

pub struct CapturePanel<R: Runtime> {
    app: AppHandle<R>,
    url: WebviewUrl,
}

impl<R: Runtime> CapturePanel<R> {
    pub fn new(app: AppHandle<R>, url: WebviewUrl) -> Result<Self, Error> {
        if app
            .try_state::<tauri_nspanel::WebviewPanelManager<R>>()
            .is_none()
        {
            return Err(Error::CaptureUnregistered);
        }
        Ok(Self { app, url })
    }

    pub fn configure(&self, chord: Option<&str>) -> Result<(), Error> {
        replace_binding(&self.app, chord)
    }

    pub fn show(&self) -> Result<CapturePanelState, Error> {
        let url = self.url.clone();
        self.on_main(move |app| {
            let panel = match app.get_webview_panel(LABEL) {
                Ok(panel) => panel,
                Err(_) => {
                    let window = WebviewWindowBuilder::new(app, LABEL, url)
                        .title("Capture a Todo")
                        .inner_size(560.0, 240.0)
                        .visible(false)
                        .focused(false)
                        .decorations(false)
                        .resizable(false)
                        .skip_taskbar(true)
                        .build()?;
                    let panel = match window.to_panel::<NativeCapturePanel<R>>() {
                        Ok(panel) => panel,
                        Err(error) => {
                            window.destroy()?;
                            return Err(error.into());
                        }
                    };
                    if let Err(error) = panel
                        .add_style_mask(tauri_nspanel::panel::NSWindowStyleMask::NonactivatingPanel)
                    {
                        if let Some(window) = panel.to_window() {
                            window.destroy()?;
                        }
                        return Err(error.into());
                    }
                    panel.set_floating_panel(true);
                    panel.set_hides_on_deactivate(true);
                    panel
                }
            };
            if !panel.is_visible() {
                let window = app
                    .get_webview_window(LABEL)
                    .ok_or(Error::CaptureNoWebview)?;
                let monitor = invoking_display(app)?;
                window
                    .set_position(monitor.position().to_logical::<f64>(monitor.scale_factor()))?;
                window.move_window(Position::Center)?;
                let area = monitor.work_area();
                let size = window.outer_size()?;
                let position = window.outer_position()?;
                let max_x = area.position.x + area.size.width.saturating_sub(size.width) as i32;
                let max_y = area.position.y + area.size.height.saturating_sub(size.height) as i32;
                window.set_position(tauri::PhysicalPosition::new(
                    position.x.clamp(area.position.x, max_x),
                    position.y.clamp(area.position.y, max_y),
                ))?;
                panel.order_front_regardless();
            }
            Ok(CapturePanelState {
                visible: panel.is_visible(),
                can_become_main: panel.can_become_main_window(),
            })
        })
    }

    pub fn dismiss(&self) -> Result<CapturePanelState, Error> {
        self.on_main(|app| {
            let panel = app
                .get_webview_panel(LABEL)
                .map_err(Error::CaptureMissing)?;
            panel.hide();
            Ok(CapturePanelState {
                visible: panel.is_visible(),
                can_become_main: panel.can_become_main_window(),
            })
        })
    }

    pub fn release(&self) -> Result<(), Error> {
        self.on_main(|app| {
            if let Ok(panel) = app.get_webview_panel(LABEL) {
                panel.hide();
                if let Some(window) = panel.to_window() {
                    window.destroy()?;
                }
            }
            Ok(())
        })
    }

    fn on_main<T: Send + 'static>(
        &self,
        work: impl FnOnce(&AppHandle<R>) -> Result<T, Error> + Send + 'static,
    ) -> Result<T, Error> {
        if MainThreadMarker::new().is_some() {
            return work(&self.app);
        }
        let app = self.app.clone();
        let (send, receive) = mpsc::sync_channel(1);
        self.app.run_on_main_thread(move || {
            let result = if MainThreadMarker::new().is_some() {
                work(&app)
            } else {
                Err(Error::OffMainThread)
            };
            let _ = send.send(result);
        })?;
        receive.recv()?
    }
}

pub fn invoking_display<R: Runtime>(app: &AppHandle<R>) -> Result<Monitor, Error> {
    let primary = app.primary_monitor()?.ok_or(Error::NoDisplay)?;
    let point = pointer_in_points(app.cursor_position()?, primary.scale_factor());
    app.monitor_from_point(point.x, point.y)?
        .ok_or(Error::NoDisplay)
}

fn pointer_in_points(pointer: PhysicalPosition<f64>, primary_scale: f64) -> LogicalPosition<f64> {
    pointer.to_logical(primary_scale)
}

pub fn register_capture<R: Runtime>(builder: tauri::Builder<R>) -> tauri::Builder<R> {
    let lifetime = tauri::plugin::Builder::<R, ()>::new("capture-panel")
        .invoke_handler(tauri::generate_handler![control])
        .setup(|app, _| {
            app.manage(Binding::default());
            Ok(())
        })
        .on_event(|app, event| {
            if matches!(event, tauri::RunEvent::Exit)
                && let Err(error) =
                    CapturePanel::new(app.clone(), WebviewUrl::App("index.html".into()))
                        .and_then(|panel| panel.release())
            {
                let cause = match error {
                    Error::CaptureUnregistered => "panel integration is not registered",
                    _ => "native panel dispatch failed",
                };
                log::warn!(target: "roundup::shell", "release Capture panel: {cause}");
            }
        })
        .build();
    builder
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_nspanel::init())
        .plugin(tauri_plugin_positioner::init())
        .plugin(lifetime)
}

#[derive(serde::Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
enum CaptureRequest {
    Configure { chord: Option<String> },
    Show,
    Dismiss,
    Publish { snapshot: serde_json::Value },
    Act { action: serde_json::Value },
}

#[derive(Default)]
struct Binding(std::sync::Mutex<Option<tauri_plugin_global_shortcut::Shortcut>>);

#[tauri::command]
async fn control<R: Runtime>(
    app: AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    request: CaptureRequest,
) -> Result<(), String> {
    run(app, window, request)
        .await
        .map_err(|error| error.to_string())
}

async fn run<R: Runtime>(
    app: AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    request: CaptureRequest,
) -> Result<(), Error> {
    use tauri::Emitter;
    let allowed = match &request {
        CaptureRequest::Act { .. } => window.label() == LABEL,
        _ => window.label() == "main",
    };
    if !allowed {
        return Err(Error::CaptureNotOwned);
    }
    tauri::async_runtime::spawn_blocking(move || {
        let panel =
            || CapturePanel::new(app.clone(), WebviewUrl::App("index.html?capture=1".into()));
        match request {
            CaptureRequest::Configure { chord } => panel()?.configure(chord.as_deref()),
            CaptureRequest::Show => panel()?.show().map(|_| ()),
            CaptureRequest::Dismiss => panel()?.dismiss().map(|_| ()),
            CaptureRequest::Publish { snapshot } => {
                Ok(app.emit_to(LABEL, "capture-state", snapshot)?)
            }
            CaptureRequest::Act { action } => Ok(app.emit_to("main", "capture-action", action)?),
        }
    })
    .await?
}

fn replace_binding<R: Runtime>(app: &AppHandle<R>, chord: Option<&str>) -> Result<(), Error> {
    use tauri::Emitter;
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
    let next = chord
        .map(str::parse::<Shortcut>)
        .transpose()
        .map_err(tauri_plugin_global_shortcut::Error::from)?;
    let binding = app.state::<Binding>();
    let mut previous = binding.0.lock().map_err(|_| Error::ShortcutPoisoned)?;
    if *previous == next {
        return Ok(());
    }
    if let Some(next) = next {
        let down = std::sync::atomic::AtomicBool::new(false);
        app.global_shortcut()
            .on_shortcut(next, move |app, _, event| {
                use std::sync::atomic::Ordering;
                if event.state == ShortcutState::Released {
                    down.store(false, Ordering::Relaxed);
                } else if !down.swap(true, Ordering::Relaxed)
                    && !app
                        .get_webview_window("main")
                        .is_some_and(|main| main.is_focused().unwrap_or(false))
                    && let Err(error) = app.emit_to("main", "capture-requested", ())
                {
                    crate::diagnostic("request Capture", &error);
                }
            })
            .map_err(Error::ShortcutTaken)?;
    }
    if let Some(old) = *previous
        && let Err(error) = app.global_shortcut().unregister(old)
    {
        if let Some(next) = next
            && let Err(rollback) = app.global_shortcut().unregister(next)
        {
            return Err(Error::ShortcutRollback {
                rollback,
                release: error,
            });
        }
        return Err(Error::ShortcutRelease(error));
    }
    *previous = next;
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use tauri::{LogicalPosition, PhysicalPosition};

    pub fn u3787f_invoking_display_reads_the_pointer_in_points() {
        for (pointer, scale, point) in [
            ((400.0, 400.0), 2.0, (200.0, 200.0)),
            ((1820.0, 316.0), 2.0, (910.0, 158.0)),
            ((3424.0, 1080.0), 2.0, (1712.0, 540.0)),
            ((-600.0, 300.0), 2.0, (-300.0, 150.0)),
            ((910.0, 158.0), 1.0, (910.0, 158.0)),
        ] {
            assert_eq!(
                super::pointer_in_points(PhysicalPosition::new(pointer.0, pointer.1), scale),
                LogicalPosition::new(point.0, point.1),
            );
        }
    }
}
