use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;

use contracts::extension_install::{
    AvailableExtension, CommitParams, ExtensionRow, ExtensionSource, StageParams, Staged,
};
use rpc::{RpcError, code};
use serde::{Deserialize, Serialize};

use super::{Host, manifest};

const INDEX: &str = "index.json";
const RECORD: &str = "rup-install.json";

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Installed {
    pub source: String,
    pub version: Option<String>,
}

pub(super) fn recorded(folder: &Path) -> Option<Installed> {
    serde_json::from_slice(&std::fs::read(folder.join(RECORD)).ok()?).ok()
}

fn write_record(folder: &Path, record: &Installed) -> Result<(), RpcError> {
    let bytes = serde_json::to_vec(record).map_err(RpcError::internal)?;
    std::fs::write(folder.join(RECORD), bytes).map_err(RpcError::internal)
}

fn plain(id: &str) -> bool {
    let mut parts = Path::new(id).components();
    matches!(parts.next(), Some(Component::Normal(_))) && parts.next().is_none()
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        if name == ".git" {
            continue;
        }
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_tree(&entry.path(), &to.join(name))?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), to.join(name))?;
        }
    }
    Ok(())
}

fn run(program: &str, args: &[&str], cwd: &Path, source: &str) -> Result<(), RpcError> {
    let status = rpc::busy::command(program)
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|err| fetch_failed(source, &err.to_string()))?;
    if status.success() {
        Ok(())
    } else {
        Err(fetch_failed(source, &format!("{program} exited {status}")))
    }
}

fn fetch_failed(source: &str, cause: &str) -> RpcError {
    RpcError::new(
        code::INVALID_PARAMS,
        format!("could not fetch \"{source}\": {cause}"),
    )
}

fn fetch(source: &str, into: &Path) -> Result<(), RpcError> {
    if source.is_empty() || source.starts_with('-') {
        return Err(fetch_failed(source, "not a source"));
    }
    let local = Path::new(source);
    if local.is_dir() {
        copy_tree(local, into).map_err(|err| fetch_failed(source, &err.to_string()))?;
        let _ = std::fs::remove_file(into.join(RECORD));
        return Ok(());
    }
    std::fs::create_dir_all(into).map_err(RpcError::internal)?;
    let git = source.starts_with("git+")
        || source.starts_with("git@")
        || source.ends_with(".git")
        || source.starts_with("https://github.com/");
    if git {
        let url = source.strip_prefix("git+").unwrap_or(source);
        std::fs::remove_dir_all(into).map_err(RpcError::internal)?;
        let parent = into.parent().unwrap_or(Path::new("."));
        let target = into.to_string_lossy();
        run(
            "git",
            &[
                "clone",
                "--depth",
                "1",
                "-c",
                "protocol.ext.allow=never",
                "--",
                url,
                &target,
            ],
            parent,
            source,
        )?;
        let _ = std::fs::remove_dir_all(into.join(".git"));
        return Ok(());
    }
    run(
        "npm",
        &["pack", "--ignore-scripts", "--silent", "--", source],
        into,
        source,
    )?;
    let tarball = std::fs::read_dir(into)
        .map_err(RpcError::internal)?
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.extension().is_some_and(|ext| ext == "tgz"))
        .ok_or_else(|| fetch_failed(source, "npm pack made no tarball"))?;
    let unpacked = into.join("package");
    std::fs::create_dir_all(&unpacked).map_err(RpcError::internal)?;
    run(
        "tar",
        &[
            "-xzf",
            &tarball.to_string_lossy(),
            "--strip-components=1",
            "-C",
            &unpacked.to_string_lossy(),
        ],
        into,
        source,
    )?;
    let _ = std::fs::remove_file(&tarball);
    let _ = copy_tree(&unpacked, into);
    let _ = std::fs::remove_dir_all(&unpacked);
    Ok(())
}

impl Host {
    fn staging(&self) -> PathBuf {
        self.dir
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map_or_else(
                || std::env::temp_dir().join("roundup-extension-staging"),
                |parent| parent.join("extension-staging"),
            )
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "a fetch waits on the network; a lane would queue other work behind it"
    )]
    pub(crate) async fn stage(&self, p: StageParams) -> Result<Staged, RpcError> {
        let (source, installed) = match (p.source, p.dir) {
            (_, Some(dir)) if plain(&dir) => {
                let record = recorded(&self.dir.join(&dir)).ok_or_else(|| {
                    RpcError::conflict(format!("{dir} has no source to update from"))
                })?;
                (record.source, Some(dir))
            }
            (Some(source), None) => (source, None),
            _ => {
                return Err(RpcError::new(
                    code::INVALID_PARAMS,
                    "extension.stage needs a source or an installed dir",
                ));
            }
        };
        std::fs::create_dir_all(self.staging()).map_err(RpcError::internal)?;
        let staged = tempfile::Builder::new()
            .prefix("stage-")
            .tempdir_in(self.staging())
            .map_err(RpcError::internal)?
            .keep();
        let id = staged
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        let fetched = staged.clone();
        let from = source.clone();
        let result = tokio::task::spawn_blocking(move || fetch(&from, &fetched))
            .await
            .map_err(RpcError::internal)
            .and_then(|done| done);
        let read = result.and_then(|()| {
            manifest::read(&staged)
                .map(|(_, manifest)| manifest)
                .map_err(|cause| fetch_failed(&source, &cause))
        });
        let manifest = match read {
            Ok(manifest) => manifest,
            Err(err) => {
                let _ = std::fs::remove_dir_all(&staged);
                return Err(err);
            }
        };
        write_record(
            &staged,
            &Installed {
                source: source.clone(),
                version: manifest.version.clone(),
            },
        )?;
        let before = installed
            .as_ref()
            .and_then(|dir| manifest::read(&self.dir.join(dir)).ok())
            .map(|(_, old)| old.uses);
        let added = before.map_or_else(Vec::new, |old| {
            manifest
                .uses
                .iter()
                .copied()
                .filter(|capability| !old.contains(capability))
                .collect()
        });
        Ok(Staged {
            id,
            name: manifest.name,
            source,
            version: manifest.version,
            uses: manifest.uses,
            added,
        })
    }

    fn staged(&self, id: &str) -> Result<(PathBuf, manifest::Manifest), RpcError> {
        if !plain(id) {
            return Err(RpcError::not_found(format!("staged Extension {id}")));
        }
        let folder = self.staging().join(id);
        let (_, manifest) =
            manifest::read(&folder).map_err(|_| RpcError::not_found(format!("staged {id}")))?;
        Ok((folder, manifest))
    }

    pub(crate) fn install(
        &self,
        p: &CommitParams,
    ) -> Result<(ExtensionRow, tokio::task::JoinHandle<()>), RpcError> {
        let daemon = self.daemon()?;
        let (folder, manifest) = self.staged(&p.id)?;
        let target = self.dir.join(&manifest.name);
        if target.exists() || self.bundled_has(&manifest.name) {
            return Err(RpcError::conflict(format!(
                "an Extension named {} is already here",
                manifest.name
            )));
        }
        std::fs::create_dir_all(&self.dir).map_err(RpcError::internal)?;
        move_tree(&folder, &target)?;
        let scanning = Arc::clone(&daemon);
        let scan = tokio::spawn(async move {
            scanning.extensions.scan(&scanning).await;
        });
        Ok((
            ExtensionRow {
                on: Self::is_on(&daemon, &manifest.name),
                chosen: true,
                dir: manifest.name.clone(),
                name: manifest.name,
                source: ExtensionSource::Installed,
                version: manifest.version,
                value: manifest.value,
                app_wide: manifest.app_wide,
            },
            scan,
        ))
    }

    pub(crate) fn update(
        &self,
        p: &CommitParams,
    ) -> Result<(ExtensionRow, tokio::task::JoinHandle<()>), RpcError> {
        let daemon = self.daemon()?;
        let (folder, manifest) = self.staged(&p.id)?;
        let target = self.dir.join(&manifest.name);
        if recorded(&target).is_none() {
            return Err(RpcError::conflict(format!(
                "{} is not installed",
                manifest.name
            )));
        }
        let old = self.staging().join(format!("{}.old", p.id));
        std::fs::rename(&target, &old).map_err(RpcError::internal)?;
        if let Err(err) = move_tree(&folder, &target) {
            let _ = std::fs::rename(&old, &target);
            return Err(err);
        }
        let _ = std::fs::remove_dir_all(&old);
        let scanning = Arc::clone(&daemon);
        let scan = tokio::spawn(async move {
            scanning.extensions.scan(&scanning).await;
        });
        Ok((
            ExtensionRow {
                on: Self::is_on(&daemon, &manifest.name),
                chosen: true,
                dir: manifest.name.clone(),
                name: manifest.name,
                source: ExtensionSource::Installed,
                version: manifest.version,
                value: manifest.value,
                app_wide: manifest.app_wide,
            },
            scan,
        ))
    }

    pub(crate) fn available(&self) -> Vec<AvailableExtension> {
        self.bundled
            .as_ref()
            .and_then(|root| std::fs::read(root.join(INDEX)).ok())
            .and_then(|bytes| serde_json::from_slice::<Vec<AvailableExtension>>(&bytes).ok())
            .unwrap_or_default()
            .into_iter()
            .filter(|row| !self.bundled_has(&row.name))
            .collect()
    }

    fn bundled_has(&self, name: &str) -> bool {
        self.bundled
            .as_ref()
            .is_some_and(|root| manifest::fingerprint(&root.join(name)).is_some())
    }
}

fn move_tree(from: &Path, to: &Path) -> Result<(), RpcError> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    copy_tree(from, to).map_err(RpcError::internal)?;
    let _ = std::fs::remove_dir_all(from);
    Ok(())
}
