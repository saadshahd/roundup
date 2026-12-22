use std::future::Future;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tauri::{AppHandle, Manager, Runtime};

use crate::AppState;
use crate::channel::Channel;

const KEEP: usize = 10;
const SUFFIX: &str = ".dSYM.tar.gz";
const ASK: Duration = Duration::from_secs(10);

pub(crate) fn dir() -> Option<PathBuf> {
    std::env::var_os("ROUNDUP_SYMBOLS")
        .filter(|folder| !folder.is_empty())
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|home| home.join(".roundup").join("symbols")))
}

fn is_uuid(text: &str) -> bool {
    text.len() == 36
        && text.char_indices().all(|(at, c)| match at {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_digit() || ('A'..='F').contains(&c),
        })
}

fn uuid_of_asset(name: &str) -> Option<&str> {
    name.strip_prefix("rupd-")
        .and_then(|rest| rest.strip_suffix(SUFFIX))
        .filter(|uuid| is_uuid(uuid))
}

fn kept_uuid(name: &str) -> Option<&str> {
    name.strip_suffix(SUFFIX).filter(|uuid| is_uuid(uuid))
}

fn prune(folder: &Path, newest: &str) -> std::io::Result<()> {
    let mut found: Vec<_> = std::fs::read_dir(folder)?
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| kept_uuid(name).is_some())
        })
        .filter_map(|entry| {
            let modified = entry.metadata().ok()?.modified().ok()?;
            Some((modified, entry.path()))
        })
        .collect();
    found.sort();
    let excess = found.len().saturating_sub(KEEP);
    for (_, path) in found
        .into_iter()
        .filter(|(_, path)| path.file_name().and_then(|name| name.to_str()) != Some(newest))
        .take(excess)
    {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

async fn write<Names, Get, Body>(folder: &Path, names: Names, get: Get) -> Result<(), String>
where
    Names: Future<Output = Result<Vec<String>, String>>,
    Get: FnOnce(String) -> Body,
    Body: Future<Output = Result<Vec<u8>, String>>,
{
    let names = names.await?;
    let (asset, uuid) = names
        .iter()
        .find_map(|name| uuid_of_asset(name).map(|uuid| (name.clone(), uuid.to_owned())))
        .ok_or_else(|| "the release holds no symbol file".to_owned())?;
    let bytes = get(asset).await?;
    std::fs::create_dir_all(folder).map_err(|error| format!("IO {:?}", error.kind()))?;
    let name = format!("{uuid}{SUFFIX}");
    let part = folder.join(format!("{name}.part"));
    std::fs::write(&part, bytes)
        .and_then(|()| std::fs::rename(&part, folder.join(&name)))
        .and_then(|()| prune(folder, &name))
        .map_err(|error| format!("IO {:?}", error.kind()))
}

pub(crate) async fn keep_quietly<Names, Get, Body>(
    channel: Channel,
    folder: Option<&Path>,
    names: Names,
    get: Get,
) where
    Names: Future<Output = Result<Vec<String>, String>>,
    Get: FnOnce(String) -> Body,
    Body: Future<Output = Result<Vec<u8>, String>>,
{
    if channel != Channel::Dev {
        return;
    }
    let result = match folder {
        Some(folder) => write(folder, names, get).await,
        None => Err("no home folder".to_owned()),
    };
    if let Err(why) = result {
        crate::diagnostics::report("keep the symbol file", &why);
    }
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("roundup")
        .timeout(ASK)
        .build()
        .map_err(|_| "no HTTP client".to_owned())
}

async fn fetch(client: &reqwest::Client, url: tauri::Url) -> Result<Vec<u8>, String> {
    let answer = client
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| {
            error.status().map_or_else(
                || "unreachable".to_owned(),
                |status| format!("HTTP {status}"),
            )
        })?;
    answer
        .bytes()
        .await
        .map(|bytes| bytes.to_vec())
        .map_err(|_| "the download broke off".to_owned())
}

fn listing(url: &tauri::Url) -> Option<tauri::Url> {
    let parts: Vec<_> = url.path_segments()?.collect();
    let [owner, repo, "releases", "download", tag, _] = parts.as_slice() else {
        return None;
    };
    tauri::Url::parse(&format!(
        "https://api.github.com/repos/{owner}/{repo}/releases/tags/{tag}"
    ))
    .ok()
}

pub(crate) async fn keep<R: Runtime>(app: &AppHandle<R>, installed: &tauri::Url) {
    let channel = app.state::<AppState>().config().channel;
    if channel != Channel::Dev {
        return;
    }
    let folder = dir();
    let client = client();
    let names = async {
        let client = client.as_ref().map_err(Clone::clone)?;
        let at = listing(installed).ok_or_else(|| "the feed's url names no release".to_owned())?;
        let body = fetch(client, at).await?;
        let release: serde_json::Value = serde_json::from_slice(&body)
            .map_err(|_| "the release listing is not JSON".to_owned())?;
        Ok(release
            .get("assets")
            .and_then(serde_json::Value::as_array)
            .map(|assets| {
                assets
                    .iter()
                    .filter_map(|asset| asset.get("name")?.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default())
    };
    let (client, installed) = (&client, installed);
    let get = |name: String| async move {
        let client = client.as_ref().map_err(Clone::clone)?;
        let url = installed
            .join(&name)
            .map_err(|_| "no symbol file url".to_owned())?;
        fetch(client, url).await
    };
    keep_quietly(channel, folder.as_deref(), names, get).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    const UUID: &str = "0123ABCD-0123-0123-0123-0123456789AB";

    fn names(list: &[&str]) -> impl Future<Output = Result<Vec<String>, String>> {
        let list: Vec<String> = list.iter().map(|name| (*name).to_owned()).collect();
        async move { Ok(list) }
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "a test thread is not the main thread"
    )]
    fn run<T>(future: impl Future<Output = T>) -> T {
        tauri::async_runtime::block_on(future)
    }

    #[test]
    fn ds11670b_a_dev_install_writes_the_symbol_file_by_uuid() {
        let folder = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
        let target = folder.path().join("symbols");
        let asked = format!("rupd-{UUID}{SUFFIX}");
        run(keep_quietly(
            Channel::Dev,
            Some(&target),
            names(&["latest.json", &asked]),
            |name| async move {
                assert_eq!(name, format!("rupd-{UUID}{SUFFIX}"));
                Ok(b"dsym".to_vec())
            },
        ));
        assert_eq!(
            std::fs::read(target.join(format!("{UUID}{SUFFIX}"))).ok(),
            Some(b"dsym".to_vec())
        );
        assert_eq!(
            std::fs::read_dir(&target).map(Iterator::count).ok(),
            Some(1)
        );
    }

    #[test]
    fn ds11670b_a_failed_symbol_download_still_installs() {
        let folder = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
        let asked = format!("rupd-{UUID}{SUFFIX}");
        let installed = run(async {
            keep_quietly(
                Channel::Dev,
                Some(folder.path()),
                names(&[&asked]),
                |_| async { Err("HTTP 404".to_owned()) },
            )
            .await;
            keep_quietly(
                Channel::Dev,
                Some(folder.path()),
                async { Err("unreachable".to_owned()) },
                |_| async { Ok(Vec::new()) },
            )
            .await;
            crate::updater::install_then_leave(async { Ok(()) }, async { Ok(()) }).await
        });
        assert_eq!(installed, Ok(()));
        assert_eq!(
            std::fs::read_dir(folder.path()).map(Iterator::count).ok(),
            Some(0)
        );
    }

    #[test]
    fn ds11670b_stable_installs_download_no_symbol_file() {
        let folder = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
        let asked = format!("rupd-{UUID}{SUFFIX}");
        for channel in [Channel::Stable, Channel::Source] {
            run(keep_quietly(
                channel,
                Some(folder.path()),
                names(&[&asked]),
                |_| async { panic!("a {channel:?} install downloaded a symbol file") },
            ));
        }
        assert_eq!(
            std::fs::read_dir(folder.path()).map(Iterator::count).ok(),
            Some(0)
        );
    }

    #[test]
    fn ds11670c_the_eleventh_symbol_file_removes_the_oldest() {
        let folder = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
        let uuid = |n: usize| format!("{n:08X}-0000-0000-0000-000000000000");
        let start = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        for n in 0..10 {
            let file = std::fs::File::create(folder.path().join(format!("{}{SUFFIX}", uuid(n))))
                .unwrap_or_else(|_| unreachable!());
            file.set_modified(start + Duration::from_secs(n as u64 * 100))
                .unwrap_or_else(|_| unreachable!());
        }
        std::fs::write(folder.path().join("notes.txt"), "x").unwrap_or_else(|_| unreachable!());
        let asked = format!("rupd-{}{SUFFIX}", uuid(10));
        run(keep_quietly(
            Channel::Dev,
            Some(folder.path()),
            names(&[&asked]),
            |_| async { Ok(b"new".to_vec()) },
        ));
        let mut left: Vec<String> = std::fs::read_dir(folder.path())
            .unwrap_or_else(|_| unreachable!())
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();
        left.sort();
        let mut want: Vec<String> = (1..=10).map(|n| format!("{}{SUFFIX}", uuid(n))).collect();
        want.push("notes.txt".to_owned());
        want.sort();
        assert_eq!(left, want);
    }
}
