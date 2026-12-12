//! HU26: an Extension granted `github` calls the owner's `gh` through the Daemon.

use std::sync::Arc;

use contracts::extension::Capability;
use contracts::{Actor, ActorKind};
use rpc::RpcError;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::{Host, Manifest};
use crate::{Conn, Daemon};

impl Host {
    /// HU26, HU13: `$.ci.*` goes to `ci_call`; `$.github.prCreate`, `.branchRules` and `.prAutoMerge`, for an Extension granted `github`.
    pub(super) async fn github_call(
        &self,
        daemon: &Arc<Daemon>,
        manifest: &Manifest,
        path: &str,
        params: Value,
    ) -> Result<Value, RpcError> {
        let (permission, function) = path.split_once('.').unwrap_or((path, ""));
        if permission == "ci" {
            return self.ci_call(daemon, manifest, function, params).await;
        }
        if !manifest.granted.contains(&Capability::Github) {
            return Err(RpcError::forbidden(format!(
                "{} is not granted the github capability",
                manifest.name
            )));
        }
        if !matches!(function, "prCreate" | "branchRules" | "prAutoMerge") {
            return Err(RpcError::method_not_found(&format!("github.{function}")));
        }
        Self::dispatch_as(daemon, manifest, &format!("github.{function}"), params).await
    }

    /// One method of the Daemon, called as the Extension's own `ext:` Actor.
    pub(super) async fn dispatch_as(
        daemon: &Arc<Daemon>,
        manifest: &Manifest,
        method: &str,
        params: Value,
    ) -> Result<Value, RpcError> {
        let mut conn = Conn {
            attested: false,
            settings_granted: manifest.granted.contains(&Capability::AgentsSettings),
            guest: None,
            actor: Actor {
                kind: ActorKind::Ext,
                id: format!("ext:{}", manifest.dir),
                parent: None,
            },
            peer: None,
            peer_key: None,
            events: mpsc::unbounded_channel().0,
            output: None,
        };
        let request = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let actor = conn.actor.clone();
        let reply = match daemon
            .dispatch_parsed(&mut conn, request, Some(actor))
            .await
        {
            Some(frame) => frame.into_value().map_err(RpcError::internal)?,
            None => Value::Null,
        };
        match reply.get("error") {
            Some(error) => Err(serde_json::from_value(error.clone())
                .unwrap_or_else(|_| RpcError::internal("the call failed"))),
            None => Ok(reply.get("result").cloned().unwrap_or(Value::Null)),
        }
    }
}
