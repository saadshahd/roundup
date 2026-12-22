use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use semver::Version;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tokio::sync::Notify;

use crate::{AppState, Unpoisoned, core_update, updater};

const EVENT: &str = "updates-changed";

const EVERY: Duration = Duration::from_secs(60 * 60);

const GRACE: Duration = Duration::from_secs(2);

struct Looking {
    on: AtomicBool,
    told: AtomicBool,
    now: Notify,
}

pub(crate) fn on<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.try_state::<Looking>()
        .is_none_or(|looking| looking.on.load(Ordering::SeqCst))
}

pub(crate) async fn set_on<R: Runtime>(app: &AppHandle<R>, on: bool) {
    let Some(looking) = app.try_state::<Looking>() else {
        return;
    };
    let was = looking.on.swap(on, Ordering::SeqCst);
    let first = !looking.told.swap(true, Ordering::SeqCst);
    if on {
        if !was || first {
            looking.now.notify_one();
        }
    } else if was {
        forget(app);
        tell(app).await;
    }
}

fn forget<R: Runtime>(app: &AppHandle<R>) {
    updater::forget(app);
    if let Some(newest) = app.try_state::<CoreNewest>() {
        *newest.0.lock().unpoisoned() = None;
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Row {
    pub version: String,
    pub ready: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Updates {
    pub roundup: Option<Row>,
    pub core: Option<Row>,
}

#[derive(Default)]
struct CoreNewest(Mutex<Option<Version>>);

pub(crate) fn watch<R: Runtime>(app: &AppHandle<R>, feed: bool, core_feed: Option<String>) {
    app.manage(CoreNewest::default());
    app.manage(Looking {
        on: AtomicBool::new(true),
        told: AtomicBool::new(false),
        now: Notify::new(),
    });
    if feed {
        app.manage(updater::Offered::default());
    }
    if !feed && core_feed.is_none() {
        return;
    }
    app.manage(Feeds {
        feed,
        core: core_feed,
    });
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut every = tokio::time::interval_at(tokio::time::Instant::now() + GRACE, EVERY);
        let looking = app.state::<Looking>();
        loop {
            tokio::select! {
                _ = every.tick() => {}
                () = looking.now.notified() => every.reset(),
            }
            if !on(&app) {
                continue;
            }
            if let Err(why) = look(&app).await {
                crate::diagnostics::report("read the update feeds", &why);
            }
            if !on(&app) {
                forget(&app);
                tell(&app).await;
            }
        }
    });
}

struct Feeds {
    feed: bool,
    core: Option<String>,
}

pub(crate) async fn look<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let Some(feeds) = app.try_state::<Feeds>() else {
        return Ok(());
    };
    let (own, core) = tokio::join!(
        async {
            if feeds.feed {
                updater::look(app)
                    .await
                    .map(drop)
                    .map_err(|why| why.to_string())
            } else {
                Ok(())
            }
        },
        async {
            match &feeds.core {
                Some(url) => look_core(app, url).await,
                None => Ok(()),
            }
        },
    );
    tell(app).await;
    let failed: Vec<String> = [own, core].into_iter().filter_map(Result::err).collect();
    if failed.is_empty() {
        Ok(())
    } else {
        Err(failed.join("; "))
    }
}

pub(crate) async fn tell<R: Runtime>(app: &AppHandle<R>) {
    if let Err(error) = app.emit(EVENT, read(app).await) {
        crate::diagnostics::failure("send the update facts", &error);
    }
}

async fn look_core<R: Runtime>(app: &AppHandle<R>, url: &str) -> Result<(), String> {
    let version = core_update::newest(url).await?;
    *app.state::<CoreNewest>().0.lock().unpoisoned() = Some(version);
    Ok(())
}

pub(crate) async fn read<R: Runtime>(app: &AppHandle<R>) -> Updates {
    let state = app.state::<AppState>();
    let core = core_update::installed(state.config()).await.map(|version| {
        let newest = app
            .try_state::<CoreNewest>()
            .and_then(|newest| newest.0.lock().unpoisoned().clone());
        Row {
            ready: core_update::ready(&version, newest.as_ref()).map(|ready| ready.to_string()),
            version: version.to_string(),
        }
    });
    Updates {
        roundup: updater::row(app),
        core,
    }
}
