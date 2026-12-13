//! RM9814d: Todos brought in from another Project's Daemon.

use std::collections::HashMap;

use contracts::agent::{MovedTodo, MovedTodoId};
use contracts::{Actor, ActorKind};
use rusqlite::params;

use crate::Todos;
use crate::error::Error;
use crate::store::creator_json;

/// What the target reissued: Rail ids of the source to the target's, Pad names likewise, and the
/// target's own Project key for the links.
pub struct Landing<'a> {
    pub nodes: &'a HashMap<String, String>,
    pub pads: &'a HashMap<String, String>,
    pub project_key: &'a str,
}

impl Todos {
    /// Every Todo in `moved` is written here with its comments and links, or none is. Ids are
    /// reissued; blockers between moved Todos follow the new ids, and a blocker that stayed behind
    /// is dropped. An owner Agent follows `landing.nodes`; one that did not move leaves the Todo
    /// Unassigned. The ids are in the order given.
    pub fn import_moved(
        &self,
        moved: &[MovedTodo],
        landing: &Landing<'_>,
    ) -> Result<Vec<MovedTodoId>, Error> {
        let store = self.store()?;
        let tx = store.db.unchecked_transaction()?;
        let mut made: Vec<MovedTodoId> = Vec::new();
        for MovedTodo { todo, comments } in moved {
            let home = todo
                .home
                .as_ref()
                .and_then(|home| landing.nodes.get(home))
                .map(String::as_str);
            let owner = todo.owner.as_ref().and_then(|owner| follow(owner, landing));
            tx.execute(
                "INSERT INTO todos (title, body, done, created_at, updated_at, creator, home, owner, priority, pr, metric, kill_on, handling, pos)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, (SELECT COALESCE(MAX(pos), 0) + 1 FROM todos))",
                params![
                    todo.title,
                    todo.body,
                    todo.done,
                    todo.created_at,
                    todo.updated_at,
                    creator_json(&todo.creator)?,
                    home,
                    owner.as_ref().map(creator_json).transpose()?,
                    todo.priority.map(|value| serde_json::to_string(&value)).transpose()?,
                    todo.pr,
                    todo.metric,
                    todo.kill_on,
                    todo.handling.map(|value| serde_json::to_string(&value)).transpose()?,
                ],
            )?;
            let to = u32::try_from(tx.last_insert_rowid()).map_err(Error::internal)?;
            for comment in comments {
                tx.execute(
                    "INSERT INTO comments (todo, author, body, created_at, read) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        to,
                        creator_json(&comment.author)?,
                        comment.body,
                        comment.created_at,
                        comment.read
                    ],
                )?;
            }
            for url in &todo.refs {
                let (target, url) = relink(url, landing)?;
                tx.execute(
                    "INSERT OR IGNORE INTO todo_refs (todo, target, url) VALUES (?1, ?2, ?3)",
                    params![to, target, url],
                )?;
            }
            store.record_change(to, None, 0, &todo.creator)?;
            made.push(MovedTodoId { from: todo.id, to });
        }
        for MovedTodo { todo, .. } in moved {
            let Some(to) = made.iter().find(|id| id.from == todo.id).map(|id| id.to) else {
                continue;
            };
            for blocker in &todo.blockers {
                if let Some(blocker) = made.iter().find(|id| id.from == *blocker) {
                    tx.execute(
                        "INSERT OR IGNORE INTO blockers (todo, blocker) VALUES (?1, ?2)",
                        [to, blocker.to],
                    )?;
                }
            }
        }
        tx.commit()?;
        Ok(made)
    }
}

fn follow(owner: &Actor, landing: &Landing<'_>) -> Option<Actor> {
    if owner.kind != ActorKind::Agent {
        return Some(owner.clone());
    }
    landing.nodes.get(&owner.id).map(|id| Actor {
        id: id.clone(),
        ..owner.clone()
    })
}

/// A link to a Pad that moved names the new Pad in this Project; any other link stays as it is.
fn relink(url: &str, landing: &Landing<'_>) -> Result<(String, String), Error> {
    let link = pads::reference::parse(url)
        .map_err(|why| Error::InvalidParams(format!("not a Pad link: {why}")))?;
    let Some(to) = landing.pads.get(&link.name) else {
        return Ok((link.target(), url.to_owned()));
    };
    let mut relinked = contracts::link::object_link("pad", to, landing.project_key);
    if let Some((_, fragment)) = url.split_once('#') {
        relinked.push('#');
        relinked.push_str(fragment);
    }
    let target = pads::reference::parse(&relinked)
        .map_err(Error::internal)?
        .target();
    Ok((target, relinked))
}
