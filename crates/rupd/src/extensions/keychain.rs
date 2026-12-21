use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use base64::{Engine, engine::general_purpose::STANDARD};
use parking_lot::Mutex;
use security_framework::os::macos::{keychain::SecKeychain, passwords::find_generic_password};

use super::secrets::SecretStore;

#[cfg(test)]
mod tests;

const TOOL: &str = "/usr/bin/security";
const SERVICE: &str = "roundup.extension.secret";
pub(super) const OLD_SERVICE: &str = "roundup.extension";
const LINE_MAX: usize = 4095;
const NOT_FOUND: i32 = 44;
const OLD_NOT_FOUND: i32 = -25300;

#[derive(Default)]
pub(crate) struct Keychain {
    file: Option<PathBuf>,
    turn: Mutex<()>,
}

impl Keychain {
    #[cfg(test)]
    pub(super) fn at(file: PathBuf) -> Self {
        Self {
            file: Some(file),
            turn: Mutex::default(),
        }
    }

    fn item(
        &self,
        verb: &str,
        service: &str,
        account: &str,
        flags: &[&str],
    ) -> Result<Option<Output>, String> {
        let output = Command::new(TOOL)
            .args([verb, "-s", service, "-a", account])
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
        let Some(output) = self.item("find-generic-password", SERVICE, account, &["-w"])? else {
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
                "the Keychain takes no quote, backslash or control character in the names of {account:?}"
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
        let kept = self.item("find-generic-password", SERVICE, account, &[])?;
        if kept.is_some_and(|item| comment(&item.stdout) != note) {
            self.remove(SERVICE, account)?;
        }
        let mut tool = Command::new(TOOL)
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

    fn read_old(&self, account: &str) -> Result<Option<String>, String> {
        let files = self
            .file
            .as_ref()
            .map(SecKeychain::open)
            .transpose()
            .map_err(|err| format!("the Keychain did not open: {err}"))?;
        match find_generic_password(
            files.as_ref().map(std::slice::from_ref),
            OLD_SERVICE,
            account,
        ) {
            Ok((value, _)) => String::from_utf8(value.to_vec())
                .map(Some)
                .map_err(|_| format!("the old Keychain item for {account} is not text")),
            Err(err) if err.code() == OLD_NOT_FOUND => Ok(None),
            Err(err) => Err(format!(
                "the Keychain refused the old item for {account}: {err}"
            )),
        }
    }

    fn remove(&self, service: &str, account: &str) -> Result<(), String> {
        self.item("delete-generic-password", service, account, &[])
            .map(drop)
    }

    fn read_or_move(&self, account: &str) -> Result<Option<String>, String> {
        if let Some(value) = self.read(account)? {
            return Ok(Some(value));
        }
        let Some(value) = self.read_old(account)? else {
            return Ok(None);
        };
        if let Err(err) = self
            .write(account, &value, "")
            .and_then(|()| self.remove(OLD_SERVICE, account))
        {
            log::warn!("old extension secret not moved: {err}");
        }
        Ok(Some(value))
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
        let _turn = self.turn.lock();
        self.write(account, value, note)?;
        self.remove(OLD_SERVICE, account)
    }

    fn note(&self, account: &str) -> Option<String> {
        [SERVICE, OLD_SERVICE].into_iter().find_map(|service| {
            self.item("find-generic-password", service, account, &[])
                .unwrap_or_else(|err| {
                    log::warn!("extension secret not looked up: {err}");
                    None
                })
                .map(|item| comment(&item.stdout))
        })
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        let _turn = self.turn.lock();
        self.remove(SERVICE, account)?;
        self.remove(OLD_SERVICE, account)
    }

    fn get(&self, account: &str) -> Option<String> {
        let _turn = self.turn.lock();
        self.read_or_move(account).unwrap_or_else(|err| {
            log::warn!("extension secret not read: {err}");
            None
        })
    }
}
