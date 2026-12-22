use std::io::Write;
use std::path::PathBuf;
use std::process::{Output, Stdio};

use base64::{Engine, engine::general_purpose::STANDARD};
use rpc::busy::command;

use super::secrets::SecretStore;

#[cfg(test)]
mod tests;

const TOOL: &str = "/usr/bin/security";
const SERVICE: &str = "roundup.extension.secret";
const LINE_MAX: usize = 4095;
const NOT_FOUND: i32 = 44;

#[derive(Default)]
pub(crate) struct Keychain {
    file: Option<PathBuf>,
}

impl Keychain {
    #[cfg(test)]
    pub(super) fn at(file: PathBuf) -> Self {
        Self { file: Some(file) }
    }

    fn item(&self, verb: &str, account: &str, flags: &[&str]) -> Result<Option<Output>, String> {
        let output = command(TOOL)
            .args([verb, "-s", SERVICE, "-a", account])
            .args(flags)
            .args(&self.file)
            .stdin(Stdio::null())
            .output()
            .map_err(|err| format!("{TOOL} did not start: {err}"))?;
        match output.status.code() {
            Some(0) => Ok(Some(output)),
            Some(NOT_FOUND) => Ok(None),
            _ => Err(format!(
                "the Keychain refused {verb} for {account}: {}",
                output.status
            )),
        }
    }

    fn read(&self, account: &str) -> Result<Option<String>, String> {
        let Some(output) = self.item("find-generic-password", account, &["-w"])? else {
            return Ok(None);
        };
        STANDARD
            .decode(output.stdout.trim_ascii())
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .map(Some)
            .ok_or_else(|| format!("the Keychain item for {account} is not one roundup wrote"))
    }

    fn write(&self, account: &str, value: &str, note: &str) -> Result<(), String> {
        let file = self.file.as_ref().map(|file| file.display().to_string());
        if [Some(account), Some(note), file.as_deref()]
            .into_iter()
            .flatten()
            .any(|word| word.contains(|c: char| c.is_control() || matches!(c, '"' | '\\')))
        {
            return Err(format!(
                "the Keychain takes no quote, backslash or control character in {account:?}"
            ));
        }
        let file = file.map(|file| format!(" \"{file}\"")).unwrap_or_default();
        let line = format!(
            "add-generic-password -U -s {SERVICE} -a \"{account}\" -j \"{note}\" -T {TOOL} -w {}{file}\n",
            STANDARD.encode(value)
        );
        if line.len() > LINE_MAX {
            return Err(format!(
                "the secret for {account} is too long for the Keychain: keep it under 2,800 bytes"
            ));
        }
        let kept = self.item("find-generic-password", account, &[])?;
        if kept.is_some_and(|item| comment(&item.stdout) != note) {
            self.delete(account)?;
        }
        let mut tool = command(TOOL)
            .arg("-i")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| format!("{TOOL} did not start: {err}"))?;
        let sent = tool
            .stdin
            .take()
            .map(|mut input| input.write_all(line.as_bytes()));
        let status = tool
            .wait()
            .map_err(|err| format!("{TOOL} did not end: {err}"))?;
        if !status.success()
            || !matches!(sent, Some(Ok(())))
            || self.read(account)?.as_deref() != Some(value)
        {
            return Err(format!(
                "the Keychain did not keep the secret for {account}: {status}"
            ));
        }
        Ok(())
    }
}

fn comment(item: &[u8]) -> String {
    String::from_utf8_lossy(item)
        .lines()
        .find_map(|line| {
            line.trim()
                .strip_prefix("\"icmt\"<blob>=\"")?
                .strip_suffix('"')
        })
        .unwrap_or_default()
        .to_owned()
}

impl SecretStore for Keychain {
    fn set(&self, account: &str, value: &str, note: &str) -> Result<(), String> {
        self.write(account, value, note)
    }

    fn note(&self, account: &str) -> Option<String> {
        self.item("find-generic-password", account, &[])
            .unwrap_or_else(|err| {
                log::warn!("extension secret not looked up: {err}");
                None
            })
            .map(|item| comment(&item.stdout))
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        self.item("delete-generic-password", account, &[]).map(drop)
    }

    fn get(&self, account: &str) -> Option<String> {
        self.read(account).unwrap_or_else(|err| {
            log::warn!("extension secret not read: {err}");
            None
        })
    }
}
