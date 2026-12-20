//! LK1–LK3: `link.read`, the content now of the object a `roundup://` URL names. Every read goes
//! through the method of that kind as the caller, so a link gives no caller more than that method.

use contracts::link::{self, LinkContent, LinkUrl};
use contracts::{ActorKind, agent, deliverable, pad, terminal, todo};
use rpc::{RpcError, code};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::{Conn, Daemon};

enum Target {
    Deliverable(String),
    Pad(String),
    Todo(u32),
    Agent(String),
    Workstream(String),
    Terminal(String),
    Restore(String),
}

fn invalid(part: impl std::fmt::Display) -> RpcError {
    RpcError::new(code::INVALID_PARAMS, format!("not a link: {part}"))
}

/// The object a link names, the Project key it carries and, for a Pad, the heading it ends in (LK4).
fn parse(url: &str) -> Result<(Target, String, Option<String>), RpcError> {
    let url =
        url::Url::parse(url).map_err(|err| invalid(format!("the URL does not parse ({err})")))?;
    if url.scheme() != "roundup" {
        return Err(invalid(format!(
            "the scheme is `{}`, not `roundup`",
            url.scheme()
        )));
    }
    let kind = url.host_str().unwrap_or_default().to_owned();
    // PL1, PL2: a shelf or settings link names a place the App opens, never an object with content.
    if matches!(kind.as_str(), "shelf" | "settings") {
        return Err(invalid(format!(
            "the kind `{kind}` is a place, not an object: it has no content to read"
        )));
    }
    if !matches!(
        kind.as_str(),
        "pad" | "walk" | "todo" | "agent" | "workstream" | "terminal" | "deliverable" | "restore"
    ) {
        return Err(invalid(format!(
            "the kind `{kind}` is not pad, walk, todo, agent, workstream, terminal, deliverable or restore"
        )));
    }
    let mut segments = url.path().strip_prefix('/').unwrap_or_default().split('/');
    let id = segments.next().unwrap_or_default();
    if id.is_empty() {
        return Err(invalid("the id is missing"));
    }
    if segments.next().is_some() {
        return Err(invalid("the path has an extra segment after the id"));
    }
    let id = percent_encoding::percent_decode_str(id)
        .decode_utf8()
        .map_err(|_| invalid("the id is not UTF-8"))?
        .into_owned();
    let mut key = None;
    for (name, value) in url.query_pairs() {
        if name != "project" {
            return Err(invalid(format!("the parameter `{name}` is not `project`")));
        }
        if key.replace(value.into_owned()).is_some() {
            return Err(invalid("`project` is given twice"));
        }
    }
    let key = key
        .filter(|key| !key.is_empty())
        .ok_or_else(|| invalid("the `project` parameter is missing"))?;
    let heading = url
        .fragment()
        .map(|fragment| {
            percent_encoding::percent_decode_str(fragment)
                .decode_utf8()
                .map(std::borrow::Cow::into_owned)
                .map_err(|_| invalid("the fragment is not UTF-8"))
        })
        .transpose()?;
    if let Some(fragment) = heading.as_deref().filter(|_| kind != "pad") {
        return Err(invalid(format!(
            "the fragment `#{fragment}` is only for a pad link"
        )));
    }
    let target = match kind.as_str() {
        "deliverable" => Target::Deliverable(id),
        // PW2: a walk link names a Pad by its name and reads as the Pad.
        "pad" | "walk" => Target::Pad(id),
        "todo" => Target::Todo(
            id.parse()
                .map_err(|_| invalid(format!("the Todo id `{id}` is not a whole number")))?,
        ),
        "agent" => Target::Agent(id),
        "workstream" => Target::Workstream(id),
        "restore" => Target::Restore(id),
        _ => Target::Terminal(id),
    };
    Ok((target, key, heading))
}

impl Daemon {
    pub(crate) async fn link_read(
        &self,
        conn: &mut Conn,
        LinkUrl { url }: LinkUrl,
    ) -> Result<LinkContent, RpcError> {
        let (target, key, heading) = parse(&url)?;
        // Publications carry their stored Project identity; their reader checks it rather than
        // the current-content link key, so neither identity can substitute for the other.
        let foreign = key != self.project_key;
        // LK6: any caller but the App's own connection reads another open Project through the
        // App; the App's own keeps `other-project`, which its native open needs.
        let relays = conn.actor.kind != ActorKind::User || !self.actions.is_app(conn.peer);
        if foreign && !matches!(&target, Target::Deliverable(_)) {
            if relays {
                let value = self.relay_link_read(&url).await?;
                return serde_json::from_value(value).map_err(RpcError::internal);
            }
            return Err(RpcError::other_project(format!(
                "the link belongs to another Project, `{key}`"
            )));
        }
        let content = match target {
            Target::Deliverable(id) => {
                let args = json!({ "project": key, "id": id });
                // A publication's key is its stored identity: this Daemon answers first, and
                // the relay takes a link it does not hold.
                let local: Result<LinkContent, RpcError> = async {
                    let record: deliverable::Deliverable = self
                        .read_as(conn, "deliverable", &id, "deliverable.get", args.clone())
                        .await?;
                    let resolution: deliverable::Resolution = self
                        .read_as(conn, "deliverable", &id, "deliverable.resolve", args)
                        .await?;
                    Ok(LinkContent::Deliverable { record, resolution })
                }
                .await;
                match local {
                    Err(_) if foreign && relays => {
                        let value = self.relay_link_read(&url).await?;
                        return serde_json::from_value(value).map_err(RpcError::internal);
                    }
                    other => other?,
                }
            }
            Target::Pad(id) => {
                let pad: pad::Pad = self
                    .read_as(conn, "pad", &id, "pad.read", json!({ "name": id }))
                    .await?;
                let section = heading
                    .map(|heading| {
                        pads::section::find(&pad.text, &pads::section::wanted(&heading))
                            .map(|found| contracts::link::Section {
                                heading: found.heading,
                                text: found.text,
                            })
                            .ok_or_else(|| {
                                RpcError::new(
                                    code::NOT_FOUND,
                                    format!("not found: pad {id} has no heading \"{heading}\""),
                                )
                            })
                    })
                    .transpose()?;
                LinkContent::Pad { id, pad, section }
            }
            Target::Todo(number) => {
                let id = number.to_string();
                let todo: todo::Todo = self
                    .read_as(conn, "todo", &id, "todo.get", json!({ "id": number }))
                    .await?;
                LinkContent::Todo { id, todo }
            }
            Target::Terminal(id) => {
                let screen: terminal::Screen = self
                    .read_as(conn, "terminal", &id, "terminal.screen", json!({ "id": id }))
                    .await
                    .map_err(|err| {
                        if matches!(err.code, code::NOT_FOUND | code::INVALID_PARAMS) {
                            RpcError::new(
                                code::NOT_FOUND,
                                format!("terminal {id} not found: a Terminal ends with the Daemon, so a link to one does not outlive it"),
                            )
                        } else {
                            err
                        }
                    })?;
                LinkContent::Terminal { id, screen }
            }
            Target::Agent(id) => {
                let node = self.node(&id, false).await?;
                let digest = match self
                    .read_as(conn, "agent", &id, "agent.digest", json!({ "id": id }))
                    .await
                {
                    Ok(digest) => Some(digest),
                    Err(err) if err.code == code::CONFLICT => None,
                    // LK5: a digest is a Door's own, so an Agent in the caller's Reach has none to give.
                    Err(err)
                        if err.code == code::FORBIDDEN && conn.actor.kind == ActorKind::Agent =>
                    {
                        self.agents.guard_reach(&conn.actor, &id, true)?;
                        None
                    }
                    Err(err) => return Err(err),
                };
                LinkContent::Agent { id, node, digest }
            }
            Target::Restore(id) => self.restore_items(conn, id).await?,
            Target::Workstream(id) => {
                let node = self.node(&id, true).await?;
                let children = self
                    .rail()
                    .await?
                    .into_iter()
                    .filter(|child| child.parent.as_deref() == Some(&id))
                    .map(|child| child.base.id)
                    .collect();
                LinkContent::Workstream { id, node, children }
            }
        };
        Ok(content)
    }

    /// SCL8683: the items the clear `id` removed, from the receipts its three kinds of removal retain.
    async fn restore_items(&self, conn: &mut Conn, id: String) -> Result<LinkContent, RpcError> {
        use contracts::workstream::ClearKind;
        let project = self.publications.project()?;
        let mut items = Vec::new();
        let operation = format!("{id}-agents");
        let removal: Option<agent::Removal> = self
            .read_as(
                conn,
                "restore",
                &id,
                "rail.deletion",
                json!({ "project": project, "operation": operation }),
            )
            .await?;
        if let Some(removal) = removal {
            let restored = removal.deletion.as_ref().is_some_and(|d| d.restored);
            items.extend(removal.removed.into_iter().map(|node| link::RestoreItem {
                kind: ClearKind::Agent,
                id: node.id,
                name: node.name,
                operation: operation.clone(),
                restorable: !restored,
            }));
        }
        let operation = format!("{id}-todos");
        let receipt: Option<todo::Deletion> = self
            .read_as(
                conn,
                "restore",
                &id,
                "todo.deletion",
                json!({ "operation": operation }),
            )
            .await?;
        if let Some(receipt) = receipt {
            let restorable = receipt.state == todo::DeletionState::Deleted;
            items.extend(receipt.deleted.into_iter().map(|number| link::RestoreItem {
                kind: ClearKind::Todo,
                id: number.to_string(),
                name: format!("Todo {number}"),
                operation: operation.clone(),
                restorable,
            }));
        }
        let (path, operation) = (self.data_dir.join("project.db"), id.clone());
        let pads =
            crate::data::blocking(path, move |db| crate::data::read_clear_pads(db, &operation))
                .await
                .map_err(RpcError::internal)?;
        for at in 0..pads {
            let operation = format!("{id}-pad-{at}");
            let receipt: Result<pad::Deletion, RpcError> = self
                .read_as(
                    conn,
                    "restore",
                    &id,
                    "pad.getDeletion",
                    json!({ "operation": operation }),
                )
                .await;
            items.push(match receipt {
                Ok(receipt) => link::RestoreItem {
                    kind: ClearKind::Pad,
                    id: receipt.pad.name.clone(),
                    name: receipt.pad.name,
                    operation,
                    restorable: !receipt.restored,
                },
                Err(err) if err.code == code::NOT_FOUND => link::RestoreItem {
                    kind: ClearKind::Pad,
                    id: operation.clone(),
                    name: format!("Pad {at}"),
                    operation,
                    restorable: false,
                },
                Err(err) => return Err(err),
            });
        }
        if items.is_empty() {
            return Err(RpcError::new(
                code::NOT_FOUND,
                format!("not found: restore {id}"),
            ));
        }
        Ok(LinkContent::Restore { id, project, items })
    }

    /// The Rail row of `id`, when it is a Workstream (`workstream`) or an Agent.
    async fn node(&self, id: &str, workstream: bool) -> Result<agent::RailNode, RpcError> {
        let is_workstream = |node: &agent::RailNode| node.kind() == agent::NodeKind::Workstream;
        self.presented_rail()
            .await?
            .into_iter()
            .find(|node| {
                node.id == id
                    && node.kind() != agent::NodeKind::Group
                    && is_workstream(node) == workstream
            })
            .ok_or_else(|| {
                let kind = if workstream { "workstream" } else { "agent" };
                RpcError::new(code::NOT_FOUND, format!("not found: {kind} {id}"))
            })
    }

    /// Call `method` for the caller, naming the `kind` and `id` when it is not found.
    async fn read_as<T: DeserializeOwned>(
        &self,
        conn: &mut Conn,
        kind: &str,
        id: &str,
        method: &str,
        args: Value,
    ) -> Result<T, RpcError> {
        let value = Box::pin(self.route(conn, method, args))
            .await
            .map_err(|err| {
                if err.code == code::NOT_FOUND && !err.message.contains(kind) {
                    // The data still tells the caller whether another Project owns the object.
                    RpcError {
                        message: format!("not found: {kind} {id}"),
                        ..err
                    }
                } else {
                    err
                }
            })?;
        serde_json::from_value(value).map_err(RpcError::internal)
    }
}
