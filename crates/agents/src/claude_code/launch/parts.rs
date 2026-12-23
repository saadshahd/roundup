#![deny(clippy::fn_params_excessive_bools)]

use super::*;

impl Launcher {
    pub(super) fn trust(&self, cwd: &Path, dirs: &[String]) -> Result<(), RpcError> {
        let _serial = TRUSTING.lock().unwrap_or_else(PoisonError::into_inner);
        let _lock = ConfigLock::take(&self.claude_json).map_err(RpcError::internal)?;
        let config = match std::fs::read_to_string(&self.claude_json) {
            Ok(text) => serde_json::from_str(&text).map_err(|err| self.unreadable(err))?,
            Err(err) if err.kind() == ErrorKind::NotFound => json!({}),
            Err(err) => return Err(self.unreadable(err)),
        };
        let config = accept_trust(config, cwd, dirs).map_err(|err| self.unreadable(err))?;
        replace_file(
            &landing(&self.claude_json).map_err(RpcError::internal)?,
            &config,
        )
        .map_err(RpcError::internal)
    }

    pub(super) fn shell_path(&self) -> OsString {
        let mut path = self
            .rup
            .parent()
            .map_or_else(OsString::new, |dir| dir.as_os_str().to_owned());
        if let Some(next) = std::env::var_os("PATH")
            .as_deref()
            .filter(|p| !p.is_empty())
        {
            path.push(":");
            path.push(next);
        }
        path
    }

    pub(super) fn unreadable(&self, err: impl std::fmt::Display) -> RpcError {
        RpcError::internal(format!("{}: {err}", self.claude_json.display()))
    }
}

pub(super) fn accept_trust(
    mut config: Value,
    cwd: &Path,
    dirs: &[String],
) -> Result<Value, &'static str> {
    let projects = object(&mut config)
        .and_then(|root| object(root.entry("projects").or_insert_with(|| json!({}))))?;
    let folders =
        std::iter::once(cwd.to_string_lossy()).chain(dirs.iter().map(|d| d.as_str().into()));
    for folder in folders {
        let project = projects
            .entry(folder.nfc().collect::<String>())
            .or_insert_with(|| json!({}));
        object(project)?.insert("hasTrustDialogAccepted".into(), true.into());
    }
    Ok(config)
}

fn object(value: &mut Value) -> Result<&mut Map<String, Value>, &'static str> {
    value.as_object_mut().ok_or("expected a JSON object")
}
