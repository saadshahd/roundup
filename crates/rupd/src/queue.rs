//! A3194 to A3197: a Workstream that owns a Todo, the Start choice, and the Queue that starts
//! Doors when their Todo is done. Only the user's own `now` and this Queue start a Door.
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use agents::Agents;
use contracts::agent::{CreateWorkstreamParams, Order, RailNode, RemoveParams, StartDoorParams};
use contracts::workstream::{QueueState, QueuedWorkstream, StartChoice, StartWorkstreamParams};
use contracts::{Actor, ActorKind, EventData};
use rpc::{Bus, Ctx, RpcError, code};

use super::Daemon;

type Starting<'a> = Pin<Box<dyn Future<Output = Result<(), RpcError>> + Send + 'a>>;

/// What the Queue remembers in memory: one pass at a time.
#[derive(Default)]
pub(crate) struct Memory {
    pub(super) pass: tokio::sync::Mutex<()>,
}

/// A3194: O3's order, seeded from the Todo.
fn seeded_order(title: &str, body: &str) -> Order {
    let title: String = title
        .split_whitespace()
        .take(contracts::agent::TITLE_CAP)
        .collect::<Vec<_>>()
        .join(" ");
    let full = if body.trim().is_empty() {
        title.clone()
    } else {
        format!("{title}: {}", body.trim())
    };
    let ask: String = full.chars().take(contracts::agent::ASK_CAP).collect();
    Order::Work {
        title: Some(title),
        ask: ask.trim().to_owned(),
        done: None,
        limits: Vec::new(),
    }
}

fn refuse(message: impl Into<String>) -> RpcError {
    RpcError::new(code::INVALID_PARAMS, message)
}

/// The pieces a pass needs, cloned out of the Daemon so the watcher can own them.
#[derive(Clone)]
pub(crate) struct Queuer {
    pub agents: Arc<Agents>,
    pub todos: Arc<todos::Todos>,
    pub bus: Bus,
    pub touches: Arc<provenance::Touches>,
    pub memory: Arc<Memory>,
}

impl Queuer {
    fn ctx(&self, actor: Actor) -> Ctx {
        Ctx {
            actor,
            bus: self.bus.clone(),
            touches: Arc::clone(&self.touches),
        }
    }

    /// Every Todo's id with whether it is done.
    async fn todo_states(&self) -> Result<HashMap<u32, bool>, RpcError> {
        Ok(self
            .todos
            .list_all()?
            .into_iter()
            .map(|t| (t.id, t.done))
            .collect())
    }

    fn changed(&self) {
        self.bus
            .emit(Actor::daemon(), EventData::WorkstreamQueueChanged);
    }

    async fn start_door(&self, actor: &Actor, id: &str) -> Result<RailNode, RpcError> {
        let start = StartDoorParams {
            prompt: None,
            cols: None,
            rows: None,
            permission_mode: None,
            engine: None,
            id: id.to_owned(),
            model: None,
            effort: None,
        };
        self.agents
            .start_door_node(&self.ctx(actor.clone()), start)
            .await
    }

    /// A3194: one call makes the Workstream, gives it the Todo and applies the Start choice.
    pub async fn start_workstream(
        &self,
        actor: &Actor,
        StartWorkstreamParams { id, name, start }: StartWorkstreamParams,
    ) -> Result<RailNode, RpcError> {
        let name = name.trim().to_owned();
        if name.is_empty() {
            return Err(refuse("name must not be empty"));
        }
        let ctx = self.ctx(actor.clone());
        let todo = self.todos.read(&ctx, id).await?;
        if todo.done {
            return Err(refuse(format!("todo {id} is done")));
        }
        if let StartChoice::AfterTodo { todo: after } = &start {
            if *after == id {
                return Err(refuse("a Todo cannot wait for itself"));
            }
            if !self.todo_states().await?.contains_key(after) {
                return Err(RpcError::not_found(format!("todo {after}")));
            }
        }
        let order = seeded_order(&todo.title, &todo.body);
        let node = self.agents.create_workstream(
            &ctx,
            CreateWorkstreamParams {
                start_attribution: None,
                name,
                parent: None,
                order: Some(order),
            },
        )?;
        let owned = async {
            self.todos.set_home(&ctx, id, Some(node.id.clone())).await?;
            let door = Actor {
                kind: ActorKind::Agent,
                id: node.id.clone(),
                parent: None,
            };
            self.todos.set_owner(&ctx, id, Some(door)).await.map(|_| ())
        }
        .await;
        if let Err(err) = owned {
            let remove = RemoveParams {
                id: node.id.clone(),
                scope: None,
                operation: None,
            };
            let _ = self.agents.remove_node(&ctx, remove).await;
            return Err(err);
        }
        match start {
            StartChoice::Now => return self.start_door(actor, &node.id).await,
            StartChoice::AfterTodo { todo } => self.agents.queue_push(&node.id, todo)?,
        }
        self.changed();
        Ok(node)
    }

    pub async fn state(&self) -> Result<QueueState, RpcError> {
        Ok(QueueState {
            entries: self.agents.queue_entries()?,
        })
    }

    pub(crate) fn dequeue(
        &self,
        QueuedWorkstream { workstream }: QueuedWorkstream,
    ) -> Result<(), RpcError> {
        if !self.agents.queue_remove(&workstream)? {
            return Err(RpcError::not_found(format!(
                "queued workstream {workstream}"
            )));
        }
        self.changed();
        Ok(())
    }

    pub(crate) async fn start_now(
        &self,
        actor: &Actor,
        QueuedWorkstream { workstream }: QueuedWorkstream,
    ) -> Result<RailNode, RpcError> {
        if !self
            .agents
            .queue_entries()?
            .iter()
            .any(|entry| entry.workstream == workstream)
        {
            return Err(RpcError::not_found(format!(
                "queued workstream {workstream}"
            )));
        }
        let node = self.start_door(actor, &workstream).await?;
        self.agents.queue_remove(&workstream)?;
        self.changed();
        Ok(node)
    }

    /// A3196: start the Doors whose Todo is done or gone. `start` is `rail.startDoor`; an entry
    /// that is not eligible keeps its place and blocks none behind it.
    pub async fn pass(
        &self,
        todos: &HashMap<u32, bool>,
        start: &mut (dyn FnMut(String) -> Starting<'static> + Send),
    ) -> Result<(), RpcError> {
        let _pass = self.memory.pass.lock().await;
        let mut changed = false;
        for entry in self.agents.queue_entries()? {
            if let StartChoice::AfterTodo { todo } = entry.start
                && todos.get(&todo) == Some(&false)
            {
                continue;
            }
            match start(entry.workstream.clone()).await {
                Ok(()) => {
                    self.agents.queue_remove(&entry.workstream)?;
                }
                Err(err) => {
                    self.agents
                        .queue_fail(&entry.workstream, Some((err.code, &err.message)))?;
                }
            }
            changed = true;
        }
        if changed {
            self.changed();
        }
        Ok(())
    }

    async fn pass_now(&self) {
        let Ok(todos) = self.todo_states().await else {
            return;
        };
        let user = Actor::user();
        let this = self.clone();
        let mut start = move |id: String| -> Starting<'static> {
            let this = this.clone();
            let user = user.clone();
            Box::pin(async move { this.start_door(&user, &id).await.map(|_| ()) })
        };
        if let Err(err) = self.pass(&todos, &mut start).await {
            log::warn!("rupd: workstream queue: {}", err.message);
        }
    }

    /// Follow the Bus: a done or deleted Todo that an entry waits for runs a pass.
    pub async fn watch(self, mut events: rpc::Live) {
        use tokio::sync::broadcast::error::RecvError;
        loop {
            match events.recv().await {
                Ok(event) => {
                    let pass = match &event.data {
                        EventData::TodoUpdated(todo) if todo.done => self.waited_for(todo.id),
                        EventData::TodoDeleted(todo) => self.waited_for(todo.id),
                        _ => false,
                    };
                    if pass {
                        self.pass_now().await;
                    }
                }
                Err(RecvError::Lagged(_)) => self.pass_now().await,
                Err(RecvError::Closed) => return,
            }
        }
    }

    fn waited_for(&self, todo: u32) -> bool {
        self.agents.queue_entries().is_ok_and(|entries| {
            entries
                .iter()
                .any(|e| e.start == StartChoice::AfterTodo { todo })
        })
    }
}

impl Daemon {
    pub(crate) fn queuer(&self) -> Queuer {
        Queuer {
            agents: Arc::clone(&self.agents),
            todos: Arc::clone(&self.todos),
            bus: self.bus.clone(),
            touches: Arc::clone(&self.touches),
            memory: Arc::clone(&self.queue),
        }
    }
}

#[cfg(test)]
mod tests;
