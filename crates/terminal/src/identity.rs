use std::future::Future;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::Shared;

pub(super) async fn mark(
    conn: &herdr::Conn,
    shared: &Shared,
    machine: Option<&str>,
    request: &mut Value,
) {
    let Some(version) = ghostty_version(conn, shared, machine.unwrap_or_default()).await else {
        return;
    };
    if let Some(env) = request.get_mut("env").and_then(Value::as_object_mut) {
        env.insert("TERM_PROGRAM".into(), json!("ghostty"));
        env.insert(
            "TERM_PROGRAM_VERSION".into(),
            json!(format!("{version} (roundup)")),
        );
    }
}

const RETRY_AFTER: Duration = Duration::from_secs(60);

pub(super) enum Probe {
    Version(String),
    Failed(Instant),
}

async fn ghostty_version(conn: &herdr::Conn, shared: &Shared, key: &str) -> Option<String> {
    version_cached(shared, key, Instant::now(), || async {
        let argv = [
            "sh".to_owned(),
            "-c".into(),
            r"stty raw -echo min 0 time 1; printf '\033[>q'; cat".into(),
        ];
        conn.exec(&argv, "/", Duration::from_secs(10))
            .await
            .ok()
            .and_then(|done| xtversion_reply(&done.stdout))
    })
    .await
}

async fn version_cached<F: Future<Output = Option<String>>>(
    shared: &Shared,
    key: &str,
    now: Instant,
    probe: impl FnOnce() -> F,
) -> Option<String> {
    match shared.ghostty.lock().ok()?.get(key) {
        Some(Probe::Version(version)) => return Some(version.clone()),
        Some(Probe::Failed(at)) if now < *at + RETRY_AFTER => return None,
        _ => {}
    }
    let version = probe().await;
    let entry = match &version {
        Some(version) => Probe::Version(version.clone()),
        None => Probe::Failed(now),
    };
    shared.ghostty.lock().ok()?.insert(key.to_owned(), entry);
    version
}

fn xtversion_reply(bytes: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    let after = text.split_once("\x1bP>|ghostty ")?.1;
    let version = after.split('\x1b').next()?.trim();
    (!version.is_empty()).then(|| version.to_owned())
}

#[cfg(test)]
pub(super) fn skip_probe(shared: &Shared, machine: &str) {
    shared.ghostty.lock().unwrap().insert(
        machine.to_owned(),
        Probe::Failed(Instant::now() + Duration::from_secs(3600)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn u5984k_a_failed_version_probe_is_retried_never_kept() {
        let dir = tempfile::tempdir().unwrap();
        let shared = crate::Terminals::open(dir.path(), rpc::Bus::new())
            .unwrap()
            .shared;
        let start = Instant::now();
        let silent = || async { None };
        let answers = || async { Some("1.3.2-dev".to_owned()) };

        assert_eq!(version_cached(&shared, "box", start, silent).await, None);
        let soon = start + Duration::from_secs(59);
        assert_eq!(version_cached(&shared, "box", soon, answers).await, None);
        let later = start + Duration::from_secs(60);
        assert_eq!(
            version_cached(&shared, "box", later, answers)
                .await
                .as_deref(),
            Some("1.3.2-dev")
        );
        let much_later = later + Duration::from_secs(600);
        assert_eq!(
            version_cached(&shared, "box", much_later, silent)
                .await
                .as_deref(),
            Some("1.3.2-dev")
        );
    }
}
