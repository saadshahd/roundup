use super::*;
use crate::tokens::{EngineFacts, Spent};
use contracts::agent::{NodeKind, RailNode};
use contracts::tokens::{TokensParams, WorkstreamTokens};

fn replies_of(
    launcher: &Launcher,
    node: &RailNode,
    engine: &str,
) -> Option<Vec<crate::tokens::Reply>> {
    if !matches!(
        models::adapter(Some(engine)),
        Ok(models::Adapter::ClaudeCode)
    ) {
        return None;
    }
    let id = node.door()?.conversation.as_deref()?;
    let path = launcher.conversation_path(Path::new(""), id).ok()?;
    std::fs::read(path)
        .ok()
        .map(|bytes| crate::tokens::read_replies(&bytes))
}

impl Agents {
    pub(super) async fn tokens_view(&self, p: TokensParams) -> Result<WorkstreamTokens, RpcError> {
        let nodes = self.shared.tree()?;
        if !nodes
            .iter()
            .any(|node| node.id == p.workstream && node.kind() == NodeKind::Workstream)
        {
            return Err(RpcError::not_found(format!(
                "no Workstream {:?} on the Rail",
                p.workstream
            )));
        }
        let status = self.engines_view().await?;
        let facts: Vec<EngineFacts> = status
            .engines
            .into_iter()
            .map(|row| EngineFacts {
                engine: row.engine,
                label: row.label,
                free: row.free,
                failed: row.failed.is_some(),
                limits: row.limits,
            })
            .collect();
        let shared = self.shared.clone();
        let workstream = p.workstream;
        crate::lane::unlaned()
            .joined(move || {
                let default_engine = claude_code::engines()
                    .first()
                    .map_or("claude-code", |own| own.0);
                let spent: Vec<Spent> = nodes
                    .iter()
                    .filter_map(|node| {
                        let owner = match node.kind() {
                            NodeKind::Workstream if node.is_agent() => node.id.clone(),
                            NodeKind::Agent => node.parent.clone()?,
                            _ => return None,
                        };
                        let engine = node
                            .door()?
                            .engine
                            .clone()
                            .unwrap_or_else(|| default_engine.to_owned());
                        Some(Spent {
                            workstream: owner,
                            door: node.kind() == NodeKind::Workstream,
                            replies: replies_of(&shared.rail_view.launcher, node, &engine),
                            engine,
                        })
                    })
                    .collect();
                crate::tokens::fold(&workstream, &spent, &facts)
            })
            .await
            .map_err(RpcError::internal)
    }
}
