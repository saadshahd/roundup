use std::collections::{HashMap, HashSet};

use contracts::agent::{MovedNode, MovedTodo, Stays};
use contracts::{Actor, ActorKind};
use rpc::RpcError;

use crate::Daemon;

fn user_moves(actor: &Actor) -> Result<(), RpcError> {
    if actor.kind == ActorKind::Ext {
        return Err(RpcError::forbidden("an Extension may not move a Rail item"));
    }
    Ok(())
}

struct Carried {
    todos: Vec<contracts::todo::Todo>,
    pads: Vec<contracts::pad::Pad>,
    stays: Vec<Stays>,
}

fn carried(
    nodes: &[MovedNode],
    todos: Vec<contracts::todo::Todo>,
    pads: Vec<contracts::pad::Pad>,
) -> Carried {
    let moving: HashSet<&str> = nodes.iter().map(|item| item.node.id.as_str()).collect();
    let owned_by_mover = |todo: &contracts::todo::Todo| {
        todo.owner.as_ref().is_some_and(|owner| {
            owner.kind == ActorKind::Agent && moving.contains(owner.id.as_str())
        })
    };
    let at_home = |home: &Option<String>| home.as_deref().is_some_and(|id| moving.contains(id));
    let mut stays = Vec::new();
    let (mut going, mut staying) = (Vec::new(), Vec::new());
    for todo in todos {
        let foreign_owner = todo.owner.as_ref().is_some_and(|owner| {
            owner.kind == ActorKind::Agent && !moving.contains(owner.id.as_str())
        });
        if owned_by_mover(&todo) || (at_home(&todo.home) && !foreign_owner) {
            going.push(todo);
        } else {
            if at_home(&todo.home) {
                stays.push(Stays {
                    title: todo.title.clone(),
                    reason: "Another row that stays here owns it.".to_owned(),
                });
            }
            staying.push(todo);
        }
    }
    let linked_by_stayer: HashSet<String> = staying
        .iter()
        .flat_map(|todo| todo.refs.iter())
        .filter_map(|url| pads::reference::parse(url).ok())
        .map(|link| link.name)
        .collect();
    let mut leaving = Vec::new();
    for pad in pads {
        if !at_home(&pad.home) {
            continue;
        }
        if linked_by_stayer.contains(&pad.name) {
            stays.push(Stays {
                title: pad.name.clone(),
                reason: "A Todo that stays here links it.".to_owned(),
            });
        } else {
            leaving.push(pad);
        }
    }
    Carried {
        todos: going,
        pads: leaving,
        stays,
    }
}

impl Daemon {
    pub(super) async fn rail_move_to_project(
        &self,
        conn: &mut crate::Conn,
        p: contracts::agent::MoveToProjectParams,
    ) -> Result<contracts::agent::RailMove, RpcError> {
        user_moves(&conn.actor)?;
        let mut bundle = self.agents.move_to_project(&p.id).await?;
        let carried = carried(&bundle.nodes, self.todos.list_all()?, self.pads.list_all()?);
        for todo in carried.todos {
            let comments = self.todos.thread(todo.id)?;
            bundle.todos.push(MovedTodo { todo, comments });
        }
        bundle.pads = carried.pads;
        bundle.stays = carried.stays;
        Ok(bundle)
    }

    pub(super) async fn rail_move_from_project(
        &self,
        conn: &mut crate::Conn,
        p: contracts::agent::RailMove,
    ) -> Result<contracts::agent::RailMoved, RpcError> {
        user_moves(&conn.actor)?;
        let (todos, pads) = (p.todos.clone(), p.pads.clone());
        self.agents
            .move_from_project(conn.actor.clone(), p, async |ids| {
                let nodes: HashMap<String, String> = ids
                    .iter()
                    .map(|id| (id.from.clone(), id.to.clone()))
                    .collect();
                let made_pads = self.pads.import_moved(&pads, &nodes)?;
                let names: HashMap<String, String> = made_pads
                    .iter()
                    .map(|pad| (pad.from.clone(), pad.to.clone()))
                    .collect();
                let landing = todos::Landing {
                    nodes: &nodes,
                    pads: &names,
                    project_key: &self.project_key,
                };
                match self.todos.import_moved(&todos, &landing) {
                    Ok(made) => Ok((made, made_pads)),
                    Err(error) => {
                        if let Err(undo) = self.pads.discard_moved(&made_pads) {
                            log::warn!("rupd: could not undo moved Pads: {undo}");
                        }
                        Err(error.into())
                    }
                }
            })
            .await
    }
}
