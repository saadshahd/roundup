use std::sync::Arc;

use contracts::Actor;
use contracts::ActorKind;
use contracts::ci::{CiComment, CiExtension, CiPad, CiPayload, CiStart, CiStop, CiTodo};
use contracts::extension::Capability;
use rpc::{RpcError, code};
use serde_json::{Value, json};

use super::{Host, Manifest};
use crate::Daemon;
use crate::github_send::{Sender, mint_run_key};

fn sender(daemon: &Daemon) -> Result<Sender, RpcError> {
    Sender::open(
        &daemon.data_dir,
        daemon.project.clone(),
        crate::github::program(),
    )
}

fn params_of<T: serde::de::DeserializeOwned>(params: Value) -> Result<T, RpcError> {
    serde_json::from_value(params)
        .map_err(|err| RpcError::new(code::INVALID_PARAMS, err.to_string()))
}

impl Host {
    pub(super) async fn ci_call(
        &self,
        daemon: &Arc<Daemon>,
        manifest: &Manifest,
        function: &str,
        params: Value,
    ) -> Result<Value, RpcError> {
        if !manifest.granted.contains(&Capability::Ci) {
            return Err(RpcError::forbidden(format!(
                "{} is not granted the ci capability",
                manifest.name
            )));
        }
        match function {
            "start" => Self::ci_start(daemon, manifest, params_of(params)?).await,
            "stop" => {
                let CiStop { todo } = params_of(params)?;
                let sender = sender(daemon)?;
                sender.owe_stop_of_todo(todo)?;
                Self::send_owed_unless_paused(daemon, &sender).await?;
                Ok(Value::Null)
            }
            _ => Err(RpcError::method_not_found(&format!("ci.{function}"))),
        }
    }

    async fn ci_start(
        daemon: &Arc<Daemon>,
        manifest: &Manifest,
        start: CiStart,
    ) -> Result<Value, RpcError> {
        let me = Actor {
            kind: ActorKind::Ext,
            id: super::node::node_id(&manifest.dir),
            parent: None,
        };
        let lease = daemon
            .todos
            .lease(start.todo)
            .map_err(RpcError::internal)?
            .filter(|lease| lease.holder.id == me.id)
            .ok_or_else(|| {
                RpcError::forbidden(format!(
                    "{} does not hold todo {}",
                    manifest.name, start.todo
                ))
            })?;
        let sender = sender(daemon)?;
        let repo = sender.repo_view().await?;
        if repo.public {
            let reports = todos::Reports::open(&daemon.data_dir).map_err(RpcError::internal)?;
            let ctx = daemon.ctx(me.clone());
            let said = reports.atomically(&ctx, |w| {
                w.say(
                    start.todo,
                    &me,
                    "This Project's repo is public, so its Todo does not run on GitHub CI: it runs on this Mac.",
                )
                .map(drop)
            });
            said.map_err(RpcError::internal)?;
            return Err(RpcError::forbidden(
                "public_repo: a public repo is refused for CI",
            ));
        }
        let payload = Self::ci_payload(daemon, manifest, &sender, &lease, start)?;
        let run_key = payload.run_key.clone();
        sender.owe_start(&payload)?;
        sender.note_repo(&run_key, &repo.name)?;
        sender.send_owed().await?;
        Ok(json!({ "run": run_key }))
    }

    fn ci_payload(
        daemon: &Daemon,
        manifest: &Manifest,
        sender: &Sender,
        lease: &todos::Lease,
        start: CiStart,
    ) -> Result<CiPayload, RpcError> {
        let todo = daemon
            .todos
            .list_all()?
            .into_iter()
            .find(|todo| todo.id == start.todo)
            .ok_or_else(|| RpcError::not_found(format!("todo {}", start.todo)))?;
        let reports = todos::Reports::open(&daemon.data_dir).map_err(RpcError::internal)?;
        let ctx = daemon.ctx(lease.holder.clone());
        let (change, pads) = reports
            .atomically(&ctx, |w| {
                let change = w.change(todo.id)?;
                let pads = todo
                    .refs
                    .iter()
                    .filter_map(|url| pads::reference::parse(url).ok())
                    .filter_map(|link| pads::source(w.db(), &link.name).ok().flatten())
                    .map(|source| CiPad {
                        name: source.pad.name,
                        text: source.pad.text,
                        revision: source.pad.revision,
                    })
                    .collect::<Vec<_>>();
                Ok((change, pads))
            })
            .map_err(RpcError::internal)?;
        let settings = daemon.extensions.settings_get(daemon, manifest)?;
        Ok(CiPayload {
            run_key: mint_run_key()?,
            hold: lease.hold.to_string(),
            todo: CiTodo {
                id: todo.id,
                title: todo.title,
                body: todo.body,
                change: u64::from(change),
                comments: daemon
                    .todos
                    .thread(todo.id)?
                    .into_iter()
                    .map(|comment| CiComment {
                        author: comment.author.id,
                        body: comment.body,
                    })
                    .collect(),
            },
            pads,
            retries: sender.runs_of(todo.id, &start.step)?,
            step: start.step,
            branch: start.branch,
            extension: CiExtension {
                dir: String::new(),
                name: manifest.name.clone(),
                grants: manifest.granted.clone(),
            },
            settings,
            answer: start.answer,
            resume_of: None,
            base: project_branch(&daemon.project),
        })
    }

    async fn send_owed_unless_paused(daemon: &Daemon, sender: &Sender) -> Result<(), RpcError> {
        if !agents::keychain::paused() {
            return sender.send_owed().await;
        }
        if let Some(daemon) = daemon.me.get().and_then(std::sync::Weak::upgrade) {
            Self::run_owed_ci(daemon);
        }
        Ok(())
    }

    pub(super) fn run_owed_ci(daemon: Arc<Daemon>) {
        tokio::spawn(async move {
            agents::keychain::wait_while_paused().await;
            let sent = match sender(&daemon) {
                Ok(sender) => sender.send_owed().await,
                Err(err) => Err(err),
            };
            if let Err(err) = sent {
                log::warn!("CI sends not made: {err}");
            }
        });
    }

    pub(super) async fn stop_ci_of_hold(&self, daemon: &Daemon, hold: u64) {
        let stopped = async {
            let sender = sender(daemon)?;
            if sender.owe_stop_of_hold(&hold.to_string())? > 0 {
                Self::send_owed_unless_paused(daemon, &sender).await?;
            }
            Ok::<(), RpcError>(())
        };
        if let Err(err) = stopped.await {
            log::warn!("CI run of hold {hold} not stopped: {err}");
        }
    }
}

fn project_branch(project: &std::path::Path) -> Option<String> {
    let out = rpc::busy::output(rpc::busy::command("git").arg("-C").arg(project).args([
        "symbolic-ref",
        "--short",
        "HEAD",
    ]))
    .ok()
    .filter(|out| out.status.success())?;
    let name = String::from_utf8(out.stdout).ok()?;
    Some(name.trim().to_owned()).filter(|name| !name.is_empty())
}
