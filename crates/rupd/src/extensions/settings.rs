//! HU9: an Extension's settings are the Project's: whether it is on here and the values of what
//! its manifest declares, kept in the Rail by folder (EP6).

use std::collections::BTreeMap;
use std::sync::Arc;

use contracts::extension::{
    Capability, ExtensionSettings, SetOnParams, SetOnResult, SetSettingParams, SettingDecl,
    SettingKind, SettingValue, StopReason,
};
use contracts::{Actor, EventData};
use rpc::{RpcError, code};
use serde_json::{Map, Value};
use tokio::task::JoinHandle;

use super::{Host, manifest, secrets};
use crate::Daemon;

/// The setting a CI-capable Extension declares for HU32's switch.
const NOTE_SWITCH: &str = "noteToCiAgent";

pub(super) fn over_defaults(
    declared: &[SettingDecl],
    saved: BTreeMap<String, Value>,
) -> BTreeMap<String, Value> {
    declared
        .iter()
        .map(|decl| (decl.name.clone(), decl.default.clone()))
        .chain(saved)
        .collect()
}

impl Host {
    pub(crate) fn setting_values(
        &self,
        daemon: &Daemon,
        dir: &str,
    ) -> Result<BTreeMap<String, Value>, RpcError> {
        let (_, saved) = self.state_of(daemon, dir)?;
        Ok(match self.state.lock().loaded.get(dir) {
            Some(loaded) => over_defaults(&loaded.settings, saved),
            None => saved,
        })
    }

    /// Whether this Project turned on the Extension in `dir`; off until it does.
    pub(super) fn is_on(daemon: &Daemon, dir: &str) -> bool {
        daemon
            .extensions
            .state_of(daemon, dir)
            .is_ok_and(|(on, _)| on)
    }

    /// An Extension with settings, or one that ships with roundup (JR22), runs only in a Project
    /// that turned it on: when this one has not, the Extension is remembered with its manifest, any process of it ends and it has no
    /// node, action or panel here. `true` when it stays off.
    pub(super) async fn stay_off(
        &self,
        daemon: &Arc<Daemon>,
        folder: &str,
        print: &str,
        manifest: &manifest::Manifest,
    ) -> bool {
        let switch = !manifest.settings.is_empty() || self.ships(folder);
        if !switch || Self::is_on(daemon, folder) {
            return false;
        }
        self.remember(folder, print.to_owned(), Some(manifest));
        if let Some(loaded) = self.state.lock().loaded.get_mut(folder) {
            loaded.off = true;
        }
        if let Some(old) = self.take_live(daemon, folder) {
            old.end(StopReason::Reload).await;
        }
        self.state.lock().supervised.remove(folder);
        daemon.bus.emit(Actor::daemon(), EventData::RailChanged);
        true
    }

    /// `$.settings.get()`: each declared setting, the Project's value or else its default.
    pub(super) fn settings_get(
        &self,
        daemon: &Daemon,
        manifest: &manifest::Manifest,
    ) -> Result<Value, RpcError> {
        let (_, saved) = self.state_of(daemon, &manifest.dir)?;
        let set = over_defaults(&manifest.settings, saved);
        let values: Map<String, Value> = manifest
            .settings
            .iter()
            .map(|decl| {
                let blank = decl.kind == SettingKind::Command
                    && !manifest.granted.contains(&Capability::Run);
                let value = if blank {
                    Value::from("")
                } else {
                    self.shown_value(&manifest.name, decl, &set)
                };
                (decl.name.clone(), value)
            })
            .collect();
        Ok(Value::Object(values))
    }

    pub(super) fn settings_secret(
        &self,
        manifest: &manifest::Manifest,
        params: &Value,
    ) -> Result<Value, RpcError> {
        let name = params.get("name").and_then(Value::as_str);
        let decl = manifest
            .settings
            .iter()
            .find(|decl| Some(decl.name.as_str()) == name && secrets::kept(decl.kind))
            .ok_or_else(|| {
                RpcError::new(
                    code::INVALID_PARAMS,
                    format!(
                        "$.settings.secret needs the name of a secret setting {} declares",
                        manifest.name
                    ),
                )
            })?;
        let account = secrets::account(&manifest.name, &decl.name);
        Ok(match decl.kind {
            SettingKind::Headers => secrets::headers(self.secrets.as_ref(), &account).into(),
            _ => self.secrets.get(&account).into(),
        })
    }

    /// HU73: `$.settings.set({ name, value })` changes a setting this Extension declares, in its own
    /// folder only; no other Extension's setting and no roundup setting is reachable from it.
    pub(super) fn settings_set(
        &self,
        daemon: &Daemon,
        manifest: &manifest::Manifest,
        params: Value,
    ) -> Result<Value, RpcError> {
        let name = params
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| RpcError::new(code::INVALID_PARAMS, "$.settings.set needs a name"))?
            .to_owned();
        let value = params.get("value").cloned().unwrap_or(Value::Null);
        let command = manifest
            .settings
            .iter()
            .any(|decl| decl.name == name && decl.kind == SettingKind::Command);
        if command {
            return Err(RpcError::forbidden(format!(
                "setting \"{name}\" is a command: only the user writes it, in the App"
            )));
        }
        self.set_setting(
            daemon,
            SetSettingParams {
                dir: manifest.dir.clone(),
                name,
                value,
            },
        )?;
        Ok(Value::Null)
    }

    /// HU32: whether a loaded Extension has its "note to a running CI Agent" switch on here.
    pub(crate) fn takes_notes(&self, daemon: &Daemon) -> bool {
        let dirs: Vec<String> = self.state.lock().loaded.keys().cloned().collect();
        dirs.iter().any(|dir| {
            self.setting_values(daemon, dir)
                .is_ok_and(|set| set.get(NOTE_SWITCH) == Some(&Value::Bool(true)))
        })
    }

    /// `extension.settings`: the Extension's on or off here and each declared setting with its value.
    pub(crate) fn settings(
        &self,
        daemon: &Daemon,
        dir: &str,
    ) -> Result<ExtensionSettings, RpcError> {
        let declared = self.declared_settings(dir)?;
        let (on, saved) = self.state_of(daemon, dir)?;
        let set = over_defaults(&declared, saved);
        let name = self
            .state
            .lock()
            .loaded
            .get(dir)
            .map(|loaded| loaded.name.clone())
            .unwrap_or_default();
        let settings = declared
            .into_iter()
            .map(|decl| {
                let value = self.shown_value(&name, &decl, &set);
                SettingValue { decl, value }
            })
            .collect();
        let (description, waiting) = self.described(dir);
        Ok(ExtensionSettings {
            dir: dir.into(),
            on,
            description,
            waiting,
            last_answer: self.last_answer(dir),
            settings,
        })
    }

    fn shown_value(
        &self,
        extension: &str,
        decl: &SettingDecl,
        set: &BTreeMap<String, Value>,
    ) -> Value {
        let account = secrets::account(extension, &decl.name);
        match decl.kind {
            SettingKind::Secret => {
                return Value::from(match self.secrets.note(&account) {
                    Some(_) => "set",
                    None => "not set",
                });
            }
            SettingKind::Headers => {
                return secrets::header_names(self.secrets.as_ref(), &account)
                    .into_iter()
                    .map(|name| (name, Value::from("set")))
                    .collect();
            }
            _ => {}
        }
        set.get(&decl.name).cloned().unwrap_or_default()
    }

    /// The manifest's one line, and what it asks that the Mac's record does not yet grant.
    fn described(&self, dir: &str) -> (Option<String>, Vec<Capability>) {
        let known = self.state.lock().loaded.get(dir).map(|loaded| {
            (
                loaded.description.clone(),
                loaded.name.clone(),
                loaded.uses.clone(),
                loaded.switch(),
            )
        });
        known.map_or_else(Default::default, |(description, name, uses, switch)| {
            let granted = self.granted(dir, &name, &uses);
            let waiting = self.added(dir, &name, &uses, &granted, switch);
            (description, waiting)
        })
    }

    pub(crate) fn set_setting(&self, daemon: &Daemon, p: SetSettingParams) -> Result<(), RpcError> {
        let declared = self.declared_settings(&p.dir)?;
        let decl = declared
            .iter()
            .find(|decl| decl.name == p.name)
            .ok_or_else(|| {
                RpcError::new(
                    code::INVALID_PARAMS,
                    format!("{} declares no setting \"{}\"", p.dir, p.name),
                )
            })?;
        if secrets::kept(decl.kind) {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                format!(
                    "setting \"{}\" is kept in the Keychain: use extension.setSecret",
                    p.name
                ),
            ));
        }
        manifest::check_value(decl, &p.value).map_err(|cause| {
            RpcError::new(
                code::INVALID_PARAMS,
                format!("setting \"{}\" {cause}", p.name),
            )
        })?;
        daemon
            .agents
            .set_extension_setting(&p.dir, &p.name, &p.value)?;
        self.publish(daemon);
        Ok(())
    }

    pub(crate) fn save_setting(
        &self,
        daemon: &Daemon,
        p: SetSettingParams,
    ) -> Result<JoinHandle<()>, RpcError> {
        let dir = p.dir.clone();
        self.set_setting(daemon, p)?;
        Ok(self.rescan(self.daemon()?, &dir))
    }

    /// Turns the Extension on or off here and starts loading it again; the task ends when it has.
    pub(crate) fn set_on(&self, p: &SetOnParams) -> Result<JoinHandle<()>, RpcError> {
        self.declared_settings(&p.dir)?;
        let daemon = self.daemon()?;
        if p.on {
            self.approve_asked(&p.dir)?;
        }
        self.keep_on(&daemon, &p.dir, p.on)?;
        Ok(self.rescan(daemon, &p.dir))
    }

    pub(super) fn rescan(&self, daemon: Arc<Daemon>, dir: &str) -> JoinHandle<()> {
        if let Some(loaded) = self.state.lock().loaded.get_mut(dir) {
            loaded.fingerprint.clear();
        }
        tokio::spawn(async move { daemon.extensions.scan(&daemon).await })
    }

    /// EP5: turning the Extension on is the owner's approval of the whole set its manifest asks,
    /// recorded for the Mac before it starts; a record that cannot be written leaves it off.
    fn approve_asked(&self, dir: &str) -> Result<(), RpcError> {
        let asked = self
            .state
            .lock()
            .loaded
            .get(dir)
            .filter(|loaded| !loaded.uses.is_empty())
            .map(|loaded| (loaded.name.clone(), loaded.uses.clone()));
        if let Some((name, uses)) = asked {
            self.approvals
                .record(dir, &name, &uses)
                .map_err(RpcError::internal)?;
        }
        Ok(())
    }

    /// What still waits for the owner's approval (EP5) after `dir` loaded, which the App asks
    /// about once.
    pub(crate) fn waiting(&self, dir: &str) -> SetOnResult {
        let state = self.state.lock();
        let waiting = state.loaded.get(dir).map_or_else(Vec::new, |loaded| {
            super::approvals::waiting(&loaded.uses, &loaded.granted)
        });
        SetOnResult { waiting }
    }

    /// The settings the loaded Extension in `dir` declares; only an Extension with a switch has
    /// Project settings.
    fn declared_settings(
        &self,
        dir: &str,
    ) -> Result<Vec<contracts::extension::SettingDecl>, RpcError> {
        match self.state.lock().loaded.get(dir) {
            None => Err(RpcError::not_found(format!("Extension {dir}"))),
            Some(loaded) if !loaded.switch() => Err(RpcError::conflict(format!(
                "{} declares no settings",
                loaded.name
            ))),
            Some(loaded) => Ok(loaded.settings.clone()),
        }
    }
}
