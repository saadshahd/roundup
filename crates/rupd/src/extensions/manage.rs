use std::path::Path;

use contracts::extension::SettingKind;
use contracts::extension_install::{ExtensionRow, ExtensionSource, RemoveParams, SetSecretParams};
use rpc::{RpcError, code};

use super::{Host, Loaded, manifest, secrets};
use crate::Daemon;

impl Host {
    pub(crate) fn list(&self, daemon: &Daemon) -> Vec<ExtensionRow> {
        let mut rows = Vec::new();
        let mut chosen = std::collections::BTreeSet::new();
        let roots = self
            .bundled
            .iter()
            .map(|root| (root, ExtensionSource::Bundled))
            .chain([(&self.dir, ExtensionSource::Installed)]);
        for (root, source) in roots {
            let mut folders: Vec<_> = std::fs::read_dir(root)
                .into_iter()
                .flatten()
                .flatten()
                .map(|entry| entry.path())
                .filter(|folder| manifest::fingerprint(folder).is_some())
                .collect();
            folders.sort();
            for folder in folders {
                let dir = folder
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                if dir.starts_with('.') {
                    continue;
                }
                let (name, version, value) = manifest::read(&folder).map_or_else(
                    |_| (dir.clone(), None, None),
                    |(_, m)| (m.name, m.version, m.value),
                );
                rows.push(ExtensionRow {
                    on: Self::is_on(daemon, &dir),
                    chosen: chosen.insert(dir.clone()),
                    dir,
                    name,
                    source,
                    version,
                    value,
                });
            }
        }
        rows
    }

    pub(crate) fn set_secret(&self, p: &SetSecretParams) -> Result<(), RpcError> {
        let (name, declared) = self.declared_in(&p.dir)?;
        let kind = declared
            .iter()
            .find(|decl| decl.name == p.name && secrets::kept(decl.kind))
            .map(|decl| decl.kind);
        let account = secrets::account(&name, &p.name);
        let kept = match (kind, p.header.as_deref()) {
            (Some(SettingKind::Secret), None) => p.value.clone(),
            (Some(SettingKind::Headers), Some(header)) if is_header_name(header) => {
                let mut rows = secrets::headers(self.secrets.as_ref(), &account);
                if p.value.is_empty() {
                    rows.remove(header);
                } else {
                    rows.insert(header.into(), p.value.clone().into());
                }
                if rows.is_empty() {
                    String::new()
                } else {
                    serde_json::Value::Object(rows).to_string()
                }
            }
            (Some(SettingKind::Headers), _) => {
                return Err(RpcError::new(
                    code::INVALID_PARAMS,
                    format!(
                        "setting \"{}\" needs a header name of letters, digits and - _ .",
                        p.name
                    ),
                ));
            }
            _ => {
                return Err(RpcError::new(
                    code::INVALID_PARAMS,
                    format!("{} declares no secret setting \"{}\"", p.dir, p.name),
                ));
            }
        };
        if kept.is_empty() {
            self.secrets.delete(&account)
        } else {
            self.secrets.set(&account, &kept)
        }
        .map_err(RpcError::internal)
    }

    pub(super) fn secret_env(&self, manifest: &manifest::Manifest) -> Vec<(String, String)> {
        self.secret_values(
            &manifest.name,
            &manifest
                .settings
                .iter()
                .filter(|decl| secrets::kept(decl.kind))
                .map(|decl| decl.name.clone())
                .collect::<Vec<_>>(),
        )
    }

    pub(crate) fn secret_values(&self, extension: &str, names: &[String]) -> Vec<(String, String)> {
        names
            .iter()
            .filter_map(|name| {
                let value = self.secrets.get(&secrets::account(extension, name))?;
                Some((name.clone(), value))
            })
            .collect()
    }

    pub(crate) fn remove(&self, p: &RemoveParams) -> Result<tokio::task::JoinHandle<()>, RpcError> {
        let daemon = self.daemon()?;
        let mut parts = Path::new(&p.dir).components();
        if !(matches!(parts.next(), Some(std::path::Component::Normal(_)))
            && parts.next().is_none())
        {
            return Err(RpcError::not_found(format!("Extension {}", p.dir)));
        }
        let installed = self.dir.join(&p.dir);
        let bundled = self.bundled.as_ref().map(|root| root.join(&p.dir));
        let loads_bundled = bundled
            .as_ref()
            .is_some_and(|folder| manifest::fingerprint(folder).is_some());
        let has_installed = manifest::fingerprint(&installed).is_some();
        if !loads_bundled && !has_installed {
            return Err(RpcError::not_found(format!("Extension {}", p.dir)));
        }
        let (name, declared) = self
            .declared_in(&p.dir)
            .unwrap_or_else(|_| (p.dir.clone(), Vec::new()));
        let name = Self::folder_name(&installed, &name);
        if let Some(live) = self
            .state
            .lock()
            .loaded
            .get_mut(&p.dir)
            .and_then(|loaded| loaded.live.take())
        {
            live.stop();
        }
        if has_installed && Path::new(&p.dir).components().count() == 1 {
            std::fs::remove_dir_all(&installed).map_err(RpcError::internal)?;
        }
        if let Some(store) = self.store.lock().as_ref() {
            store.forget(&p.dir).map_err(RpcError::internal)?;
        }
        self.approvals.forget(&p.dir).map_err(RpcError::internal)?;
        for decl in declared.iter().filter(|d| secrets::kept(d.kind)) {
            self.secrets
                .delete(&secrets::account(&name, &decl.name))
                .map_err(RpcError::internal)?;
        }
        daemon.agents.set_extension_on(&p.dir, false)?;
        if let Some(loaded) = self.state.lock().loaded.get_mut(&p.dir) {
            loaded.fingerprint.clear();
        }
        Ok(tokio::spawn(async move {
            daemon.extensions.scan(&daemon).await;
        }))
    }

    fn declared_in(
        &self,
        dir: &str,
    ) -> Result<(String, Vec<contracts::extension::SettingDecl>), RpcError> {
        match self.state.lock().loaded.get(dir) {
            None => Err(RpcError::not_found(format!("Extension {dir}"))),
            Some(loaded) => Ok((loaded.name.clone(), loaded.settings.clone())),
        }
    }

    fn folder_name(folder: &Path, fallback: &str) -> String {
        manifest::read(folder).map_or_else(|_| fallback.to_owned(), |(_, m)| m.name)
    }

    pub(super) fn remember(
        &self,
        folder: &str,
        print: String,
        manifest: Option<&manifest::Manifest>,
    ) {
        let mut state = self.state.lock();
        let loaded = state.loaded.entry(folder.into()).or_insert_with(|| Loaded {
            fingerprint: String::new(),
            name: folder.into(),
            uses: Vec::new(),
            granted: Vec::new(),
            declared: Vec::new(),
            live: None,
            shown: None,
            health: None,
            settings: Vec::new(),
            description: None,
            off: false,
        });
        loaded.fingerprint = print;
        if let Some(manifest) = manifest {
            loaded.name.clone_from(&manifest.name);
            loaded.uses.clone_from(&manifest.uses);
            loaded.granted.clone_from(&manifest.granted);
            loaded.settings.clone_from(&manifest.settings);
            loaded.description.clone_from(&manifest.description);
        }
    }
}

fn is_header_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}
