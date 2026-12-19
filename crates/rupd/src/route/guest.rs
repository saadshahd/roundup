//! SH14 to SH17: what a Guest connection may call. `RULES` is the only table a Guest reads; a
//! method it lacks is METHOD_NOT_FOUND even when `policy` serves it. Every call checks the Guest's
//! row in `GuestRoster` first, takes its Actor from the connection and sees only the shared
//! Workstream's items.

use std::collections::HashMap;
use std::sync::Arc;

use super::*;
use contracts::event::{Event, EventData};

/// A connection bound to one accepted Guest.
#[derive(Clone)]
pub(crate) struct Session {
    pub(crate) workstream: String,
    login: String,
    nodekey: String,
    agent: Option<String>,
    cut: Arc<tokio::sync::Notify>,
}

impl Session {
    fn actor(&self) -> Actor {
        Actor {
            kind: ActorKind::Guest,
            id: self.login.clone(),
            parent: self.agent.clone(),
        }
    }
}

/// Fires once the Daemon refused a Guest call, so the connection loop closes the socket.
pub(crate) fn cut_signal(conn: &Conn) -> Option<Arc<tokio::sync::Notify>> {
    conn.guest.as_ref().map(|guest| Arc::clone(&guest.cut))
}

/// The accepted Guests: (Workstream id, login) to the Tailcat node key the Guest was bound to.
#[derive(Default)]
pub(crate) struct GuestRoster(parking_lot::Mutex<HashMap<(String, String), String>>);

impl GuestRoster {
    fn holds(&self, workstream: &str, login: &str, nodekey: &str) -> bool {
        self.0
            .lock()
            .get(&(workstream.to_owned(), login.to_owned()))
            .is_some_and(|bound| bound == nodekey)
    }
}

impl Daemon {
    /// `share.accept` records the Guest here.
    pub(crate) fn admit_guest(&self, workstream: &str, login: &str, nodekey: &str) {
        self.guests.0.lock().insert(
            (workstream.to_owned(), login.to_ascii_lowercase()),
            nodekey.to_owned(),
        );
    }

    pub(crate) fn guest_holds(&self, guest: &Session) -> bool {
        self.guests
            .holds(&guest.workstream, &guest.login, &guest.nodekey)
    }

    /// `share.remove` and `share.stop` end the Guest's row; their next call is refused.
    pub(crate) fn remove_guest(&self, workstream: &str, login: &str) {
        self.guests
            .0
            .lock()
            .remove(&(workstream.to_owned(), login.to_ascii_lowercase()));
    }

    /// `share.join`: binds `conn` to the Guest when the Guest is a member bound to `nodekey`.
    pub(crate) fn bind_guest(
        &self,
        conn: &mut Conn,
        workstream: &str,
        login: &str,
        nodekey: &str,
        agent: Option<String>,
    ) -> Result<(), RpcError> {
        let login = login.to_ascii_lowercase();
        if !self.guests.holds(workstream, &login, nodekey) {
            return Err(not_a_member());
        }
        let guest = Session {
            workstream: workstream.to_owned(),
            login,
            nodekey: nodekey.to_owned(),
            agent,
            cut: Default::default(),
        };
        conn.actor = guest.actor();
        conn.guest = Some(guest);
        Ok(())
    }

    /// Answers one call of a Guest connection.
    pub(super) async fn guest_answer(
        &self,
        conn: &mut Conn,
        method: &str,
        mut params: Value,
    ) -> Result<rpc::Reply, RpcError> {
        let guest = conn.guest.clone().ok_or_else(not_a_member)?;
        if !self
            .guests
            .holds(&guest.workstream, &guest.login, &guest.nodekey)
        {
            guest.cut.notify_one();
            return Err(not_a_member());
        }
        let rule = RULES
            .iter()
            .find(|(name, _)| *name == method)
            .map(|(_, rule)| *rule)
            .ok_or_else(|| RpcError::method_not_found(method))?;
        conn.actor = guest.actor();
        let home = guest.workstream.as_str();
        match rule {
            Rule::Open => {}
            Rule::PadList | Rule::TodoList => {
                let rows = self.route(conn, method, params).await?;
                return Ok(rpc::Reply::Value(in_home(rows, home)));
            }
            Rule::Board => {
                if params.field("home").as_str() != Some(home) {
                    return Err(RpcError::not_found("the Workstream's Board"));
                }
            }
            Rule::Pad { revision } => {
                let name = params.field("name").as_str().unwrap_or_default();
                let pad = self
                    .pads
                    .get(name)?
                    .filter(|pad| pad.home.as_deref() == Some(home))
                    .ok_or_else(|| RpcError::not_found("Pad not found"))?;
                match revision {
                    Revision::Free => {}
                    Revision::Handler => {
                        require_revision(&params)?;
                    }
                    Revision::Checked => {
                        let expected = require_revision(&params)?;
                        if expected != pad.revision {
                            return Err(RpcError::conflict(format!(
                                "the Pad is at Revision {}",
                                pad.revision
                            )));
                        }
                    }
                }
            }
            Rule::Todo { revision } => {
                let id = params.field("id").as_u64();
                let found = self.todos.list_all()?.into_iter().any(|todo| {
                    Some(u64::from(todo.id)) == id && todo.home.as_deref() == Some(home)
                });
                if !found {
                    return Err(RpcError::not_found("Todo not found"));
                }
                if revision {
                    require_revision(&params)?;
                }
            }
            Rule::TodoCreate => {
                let fields = params.as_object_mut().ok_or_else(|| {
                    RpcError::new(code::INVALID_PARAMS, "params must be an object")
                })?;
                fields.remove("owner");
                fields.remove("home");
            }
            Rule::Door => {
                if params.field("to").as_str() != Some(home) {
                    return Err(RpcError::forbidden(
                        "a Guest messages the shared Workstream's Door only",
                    ));
                }
                if let Some(fields) = params.as_object_mut() {
                    fields.remove("replyTo");
                }
            }
        }
        let outcome = self.route(conn, method, params).await?;
        if matches!(rule, Rule::TodoCreate) {
            let id = outcome
                .field("id")
                .as_u64()
                .and_then(|id| u32::try_from(id).ok())
                .ok_or_else(|| RpcError::internal("a created Todo has no id"))?;
            let ctx = self.ctx(Actor::daemon());
            let homed = self.todos.set_home(&ctx, id, Some(home.to_owned())).await?;
            return rpc::reply(&homed).map(rpc::Reply::Value);
        }
        Ok(rpc::Reply::Value(outcome))
    }

    /// D11 for a Guest: whether an Event names an item of `home`, read from the stores the Guest
    /// subscribed through. Everything but Pad, Todo and bare Rail changes is dropped.
    pub(crate) fn guest_sees(&self, home: &str) -> impl Fn(&Event) -> bool + Send + 'static {
        let (todos, pads) = (Arc::clone(&self.todos), Arc::clone(&self.pads));
        let home = home.to_owned();
        let shared = home.clone();
        let todo_in = {
            let home = home.clone();
            move |id: u32| {
                todos.list_all().is_ok_and(|all| {
                    all.iter()
                        .any(|todo| todo.id == id && todo.home.as_deref() == Some(&home))
                })
            }
        };
        let pad_in = move |name: &str| {
            pads.get(name)
                .is_ok_and(|pad| pad.is_some_and(|pad| pad.home.as_deref() == Some(&home)))
        };
        move |event: &Event| match &event.data {
            EventData::TodoCreated(todo)
            | EventData::TodoUpdated(todo)
            | EventData::TodoRestored(todo) => todo.home.as_deref() == Some(&shared),
            EventData::TodoUnblocked(todo)
            | EventData::TodoCommented(todo)
            | EventData::TodoCommentsRead(todo)
            | EventData::TodoRefAdded(todo)
            | EventData::TodoRefRemoved(todo) => todo_in(todo.id),
            EventData::PadChanged(pad) | EventData::PadDeleted(pad) => pad_in(&pad.name),
            EventData::PadRenamed { name, .. } => pad_in(name),
            EventData::BoardChanged { home: changed } => *changed == shared,
            EventData::RailChanged => true,
            _ => false,
        }
    }
}

fn not_a_member() -> RpcError {
    RpcError::forbidden("not a Guest of this Workstream")
}

fn require_revision(params: &Value) -> Result<u64, RpcError> {
    params
        .field("expectedRevision")
        .as_u64()
        .ok_or_else(|| RpcError::new(code::INVALID_PARAMS, "expectedRevision is required"))
}

/// The rows of `rows` whose `home` is the shared Workstream.
fn in_home(rows: Value, home: &str) -> Value {
    match rows {
        Value::Array(rows) => Value::Array(
            rows.into_iter()
                .filter(|row| row.field("home").as_str() == Some(home))
                .collect(),
        ),
        other => other,
    }
}

#[derive(Clone, Copy)]
enum Revision {
    /// A read.
    Free,
    /// The handler checks the `expectedRevision` the call must carry.
    Handler,
    /// The method takes no `expectedRevision`, so the router compares it.
    Checked,
}

#[derive(Clone, Copy)]
enum Rule {
    Open,
    PadList,
    TodoList,
    Pad { revision: Revision },
    Todo { revision: bool },
    TodoCreate,
    Door,
    Board,
}

const READ_PAD: Rule = Rule::Pad {
    revision: Revision::Free,
};
const WRITE_PAD: Rule = Rule::Pad {
    revision: Revision::Handler,
};
const READ_TODO: Rule = Rule::Todo { revision: false };
const WRITE_TODO: Rule = Rule::Todo { revision: true };

static RULES: &[(&str, Rule)] = &[
    ("events.subscribe", Rule::Open),
    ("board.edit", Rule::Board),
    ("board.read", Rule::Board),
    ("message.send", Rule::Door),
    (
        "pad.append",
        Rule::Pad {
            revision: Revision::Checked,
        },
    ),
    ("pad.appendSection", WRITE_PAD),
    ("pad.list", Rule::PadList),
    ("pad.read", READ_PAD),
    ("pad.write", WRITE_PAD),
    ("todo.comment", READ_TODO),
    ("todo.complete", WRITE_TODO),
    ("todo.create", Rule::TodoCreate),
    ("todo.get", READ_TODO),
    ("todo.list", Rule::TodoList),
    ("todo.reopen", WRITE_TODO),
    ("todo.update", WRITE_TODO),
];
