use semver::Version;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime, Url};

use crate::{AppState, Channel, core_update, updater};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Earlier {
    pub version: String,
    pub date: String,
    pub data_newer: bool,
}

#[derive(Deserialize)]
struct Entry {
    version: String,
    date: String,
    feed: String,
    schema: usize,
}

fn versions_url<R: Runtime>(app: &AppHandle<R>) -> Option<Url> {
    let plugins = &app.config().plugins.0;
    let feed = plugins.get("updater")?["endpoints"].get(0)?.as_str()?;
    let base = feed.strip_suffix("latest.json")?;
    Url::parse(&format!("{base}versions.json")).ok()
}

async fn entries<R: Runtime>(app: &AppHandle<R>) -> Result<Vec<(Version, Entry)>, String> {
    let known = app.state::<AppState>().config().channel == Channel::Stable;
    let Some(url) = versions_url(app).filter(|_| known) else {
        return Ok(Vec::new());
    };
    let body = core_update::get(url.as_str())
        .await
        .map_err(|_| "the version list could not be read".to_owned())?;
    let all: Vec<Entry> =
        serde_json::from_slice(&body).map_err(|_| "the version list is not one".to_owned())?;
    let installed = app.package_info().version.clone();
    let mut older: Vec<(Version, Entry)> = all
        .into_iter()
        .filter_map(|entry| Some((Version::parse(&entry.version).ok()?, entry)))
        .filter(|(version, _)| *version < installed)
        .collect();
    older.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(older)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EarlierList {
    pub channel: &'static str,
    pub versions: Vec<Earlier>,
}

pub(crate) async fn list<R: Runtime>(app: &AppHandle<R>) -> Result<EarlierList, String> {
    let schema = storage::migrations().len();
    let channel = match app.state::<AppState>().config().channel {
        Channel::Stable => "Stable",
        Channel::Dev => "Dev",
        Channel::Source => "Source",
    };
    let versions = entries(app)
        .await?
        .into_iter()
        .map(|(_, entry)| Earlier {
            data_newer: entry.schema < schema,
            version: entry.version,
            date: entry.date,
        })
        .collect();
    Ok(EarlierList { channel, versions })
}

pub(crate) async fn install<R: Runtime>(app: &AppHandle<R>, version: &str) -> Result<(), String> {
    let (_, entry) = entries(app)
        .await?
        .into_iter()
        .find(|(_, entry)| entry.version == version)
        .ok_or_else(|| format!("{version} is not an earlier version"))?;
    if entry.schema < storage::migrations().len() {
        return Err(format!("{version} cannot read this data"));
    }
    let feed = Url::parse(&entry.feed).map_err(|_| "the version list names no feed".to_owned())?;
    updater::install_version(app, &entry.version, feed).await
}
