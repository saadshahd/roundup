use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rpc::{RpcError, code};
use serde::Deserialize;
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

pub const CLICKED: &str = "state-alert-clicked";

#[derive(Debug, Deserialize)]
pub struct Request {
    agent: String,
    title: String,
    body: String,
    alert: bool,
    sound: bool,
}

pub trait Notifier: Send + Sync {
    fn permission(&self) -> Option<Result<(), String>>;
    fn denied(&self) -> bool;
    fn banner(&self, agent: &str, title: &str, body: &str) -> Result<(), String>;
    fn sound(&self);
}

pub struct Alerts {
    notifier: Box<dyn Notifier>,
    permission: Mutex<Option<Result<(), String>>>,
    wait: Duration,
}

const POLL: Duration = Duration::from_millis(100);

impl Alerts {
    pub fn new(notifier: Box<dyn Notifier>) -> Self {
        Self {
            notifier,
            permission: Mutex::new(None),
            wait: Duration::from_secs(60),
        }
    }

    pub fn with_wait(notifier: Box<dyn Notifier>, wait: Duration) -> Self {
        Self {
            wait,
            ..Self::new(notifier)
        }
    }

    pub fn raise(&self, request: &Request) -> Result<(), RpcError> {
        if !request.alert && !request.sound {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                "invalid: a State alert needs an alert or a sound",
            ));
        }
        if request.sound {
            self.notifier.sound();
        }
        if !request.alert {
            return Ok(());
        }
        if self.notifier.denied() {
            return Err(RpcError::new(
                code::FORBIDDEN,
                "State alerts refused: notifications denied in System Settings",
            ));
        }
        let mut cached = self
            .permission
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let deadline = Instant::now() + self.wait;
        while cached.is_none() {
            *cached = self.notifier.permission();
            if cached.is_none() {
                if Instant::now() >= deadline {
                    break;
                }
                std::thread::park_timeout(POLL.min(self.wait));
            }
        }
        let permission = cached.clone().unwrap_or_else(|| {
            Err(format!(
                "the permission prompt went unanswered for {} s",
                self.wait.as_secs()
            ))
        });
        drop(cached);
        permission.map_err(|cause| {
            RpcError::new(code::FORBIDDEN, format!("State alerts refused: {cause}"))
        })?;
        self.notifier
            .banner(&request.agent, &request.title, &request.body)
            .map_err(RpcError::internal)
    }
}

pub struct Plugin<R: Runtime>(pub AppHandle<R>);

impl<R: Runtime> Notifier for Plugin<R> {
    fn permission(&self) -> Option<Result<(), String>> {
        #[cfg(target_os = "macos")]
        if is_bundled() {
            return native::banner_permission()
                .map(|answer| answer.map_err(|error| error.to_string()));
        }
        Some(Ok(()))
    }

    fn denied(&self) -> bool {
        #[cfg(target_os = "macos")]
        if is_bundled() {
            return native::banner_denied();
        }
        false
    }

    #[cfg(target_os = "macos")]
    fn banner(&self, agent: &str, title: &str, body: &str) -> Result<(), String> {
        bundle(&self.0.config().identifier);
        let handle = self.0.clone();
        let (agent, title, body) = (agent.to_owned(), title.to_owned(), body.to_owned());
        std::thread::Builder::new()
            .name("state-alert".into())
            .spawn(move || {
                let sent = mac_notification_sys::Notification::new()
                    .title(&title)
                    .message(&body)
                    .wait_for_click(true)
                    .send();
                match sent {
                    Ok(mac_notification_sys::NotificationResponse::Click) => {
                        clicked(&handle, &agent)
                    }
                    Ok(_) => {}
                    Err(error) => log::warn!(target: "roundup::shell", "show state alert: {error}"),
                }
            })
            .map(drop)
            .map_err(|error| error.to_string())
    }

    #[cfg(not(target_os = "macos"))]
    fn banner(&self, _agent: &str, _title: &str, _body: &str) -> Result<(), String> {
        Err("banners need macOS".into())
    }

    fn sound(&self) {
        #[cfg(target_os = "macos")]
        {
            use objc2_app_kit::NSSound;
            use objc2_foundation::ns_string;
            match NSSound::soundNamed(ns_string!("Glass")) {
                Some(sound) => {
                    sound.play();
                }
                None => {
                    log::warn!(target: "roundup::shell", "play state alert sound: no Glass sound")
                }
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn is_bundled() -> bool {
    std::env::current_exe().is_ok_and(|exe| exe.to_string_lossy().contains(".app/Contents/"))
}

#[cfg(target_os = "macos")]
fn bundle(identifier: &str) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let sender = if is_bundled() {
            identifier
        } else {
            "com.apple.Finder"
        };
        if let Err(error) = mac_notification_sys::set_application(sender) {
            log::warn!(target: "roundup::shell", "set banner application: {error}");
        }
    });
}

pub fn clicked<R: Runtime>(app: &AppHandle<R>, agent: &str) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
    if let Err(error) = app.emit(CLICKED, serde_json::json!({ "agent": agent })) {
        log::warn!(target: "roundup::shell", "report state alert click: {error}");
    }
}

#[tauri::command(async)]
pub fn state_alert(alerts: State<'_, Arc<Alerts>>, request: Request) -> Result<(), RpcError> {
    alerts.raise(&request)
}
