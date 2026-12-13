//! U7210b, FB12 (`scenarios/send-feedback.md`): the App's versions for Send feedback…. The App
//! reads no screen: no capture, so macOS asks for no Screen Recording grant.

use rpc::RpcError;
use serde::Serialize;
use tauri::{AppHandle, Runtime};

/// What the App reads from the machine. It holds no environment value: a report never carries one.
pub(crate) trait Host {
    fn macos_version(&self) -> String;
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub(crate) struct AppFacts {
    pub version: String,
    pub commit: String,
    pub macos: String,
}

/// FB12: `version` is the one the bundle was built with (`tauri.conf.json`'s, overlaid by the release
/// tag), as About and Updates show it, never the workspace crate's `0.0.0`.
pub(crate) fn facts(version: &str, host: &dyn Host) -> AppFacts {
    AppFacts {
        version: version.into(),
        commit: option_env!("ROUNDUP_COMMIT").unwrap_or_default().into(),
        macos: host.macos_version(),
    }
}

struct Machine;

impl Host for Machine {
    fn macos_version(&self) -> String {
        std::process::Command::new("sw_vers")
            .arg("-productVersion")
            .output()
            .ok()
            .filter(|out| out.status.success())
            .and_then(|out| String::from_utf8(out.stdout).ok())
            .map(|text| text.trim().to_owned())
            .unwrap_or_default()
    }
}

/// The App's facts for the dialog's versions line.
#[tauri::command]
pub(crate) async fn feedback_facts<R: Runtime>(app: AppHandle<R>) -> Result<AppFacts, RpcError> {
    let version = app.package_info().version.to_string();
    tauri::async_runtime::spawn_blocking(move || facts(&version, &Machine))
        .await
        .map_err(RpcError::internal)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host1;
    impl Host for Host1 {
        fn macos_version(&self) -> String {
            "15.1".into()
        }
    }

    #[test]
    fn u7210b_the_facts_name_version_and_os() {
        let facts = facts("0.1.0-alpha.30745", &Host1);
        assert_eq!(facts.version, "0.1.0-alpha.30745");
        assert_eq!(facts.macos, "15.1");
    }
}
