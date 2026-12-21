//! A33, RC8901h: which Agents wait on an open blocker, folded incrementally from each Todo event
//! without re-listing Todos.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use contracts::todo::Todo;
use contracts::{ActorKind, EventData};
use tokio::sync::broadcast::error::RecvError;

/// For each Agent, the lowest open blocker among its own Todos that are open and `blocked`.
#[cfg(test)]
pub fn waits(todos: &[Todo]) -> HashMap<String, u32> {
    WaitFold::seed(todos).waits().clone()
}

/// Incremental waits projection: updated in O(degree of changed Todo) per event, never re-listing
/// the Todo store.
#[derive(Default)]
pub struct WaitFold {
    /// Open Todo ids (`!todo.done`).
    open: HashSet<u32>,
    /// Open Agent-created Todos that list at least one blocker: `todo_id -> (creator_id, blockers)`.
    agent_todos: HashMap<u32, (String, Vec<u32>)>,
    /// Reverse index: `blocker_id -> open Agent-created todo_ids` listing `blocker_id`.
    dependents: HashMap<u32, HashSet<u32>>,
    /// Per Agent: `blocker_id -> count of open Agent-created Todos waiting on open blocker_id`.
    by_agent: HashMap<String, BTreeMap<u32, usize>>,
    /// Current lowest open blocker per Agent.
    current: HashMap<String, u32>,
}

impl WaitFold {
    pub fn seed(todos: &[Todo]) -> Self {
        let mut fold = Self::default();
        for todo in todos {
            fold.upsert(todo);
        }
        fold
    }

    pub fn waits(&self) -> &HashMap<String, u32> {
        &self.current
    }

    /// Fold one event, returning `(agent_id, new_wait)` for each Agent whose lowest open blocker
    /// changed.
    pub fn apply(&mut self, data: &EventData) -> Vec<(String, Option<u32>)> {
        match data {
            EventData::TodoCreated(todo)
            | EventData::TodoUpdated(todo)
            | EventData::TodoRestored(todo) => self.upsert(todo),
            EventData::TodoDeleted(todo) => self.remove(todo.id),
            // Blocker completion/deletion or set_blockers already emitted its TodoUpdated/TodoDeleted.
            _ => Vec::new(),
        }
    }

    fn upsert(&mut self, todo: &Todo) -> Vec<(String, Option<u32>)> {
        let mut touched_agents = HashSet::new();
        self.detach_agent_todo(todo.id, &mut touched_agents);

        let was_open = self.open.contains(&todo.id);
        let now_open = !todo.done;
        if was_open && !now_open {
            self.open.remove(&todo.id);
            self.adjust_dependents(todo.id, false, &mut touched_agents);
        } else if !was_open && now_open {
            self.open.insert(todo.id);
            self.adjust_dependents(todo.id, true, &mut touched_agents);
        }

        if now_open && todo.creator.kind == ActorKind::Agent && !todo.blockers.is_empty() {
            let unique: Vec<u32> = todo
                .blockers
                .iter()
                .copied()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            for &blocker in &unique {
                self.dependents.entry(blocker).or_default().insert(todo.id);
                if self.open.contains(&blocker) {
                    self.increment(&todo.creator.id, blocker);
                    touched_agents.insert(todo.creator.id.clone());
                }
            }
            self.agent_todos
                .insert(todo.id, (todo.creator.id.clone(), unique));
        }

        self.refresh_agents(touched_agents)
    }

    fn remove(&mut self, id: u32) -> Vec<(String, Option<u32>)> {
        let mut touched_agents = HashSet::new();
        self.detach_agent_todo(id, &mut touched_agents);
        if self.open.remove(&id) {
            self.adjust_dependents(id, false, &mut touched_agents);
        }
        self.refresh_agents(touched_agents)
    }

    fn detach_agent_todo(&mut self, id: u32, touched_agents: &mut HashSet<String>) {
        let Some((creator, blockers)) = self.agent_todos.remove(&id) else {
            return;
        };
        for blocker in blockers {
            if let Some(deps) = self.dependents.get_mut(&blocker) {
                deps.remove(&id);
                if deps.is_empty() {
                    self.dependents.remove(&blocker);
                }
            }
            if self.open.contains(&blocker) {
                self.decrement(&creator, blocker);
                touched_agents.insert(creator.clone());
            }
        }
    }

    fn adjust_dependents(
        &mut self,
        blocker: u32,
        opened: bool,
        touched_agents: &mut HashSet<String>,
    ) {
        let Some(deps) = self.dependents.get(&blocker) else {
            return;
        };
        let creators: Vec<String> = deps
            .iter()
            .filter_map(|dep_id| {
                self.agent_todos
                    .get(dep_id)
                    .map(|(creator, _)| creator.clone())
            })
            .collect();
        for creator in creators {
            if opened {
                self.increment(&creator, blocker);
            } else {
                self.decrement(&creator, blocker);
            }
            touched_agents.insert(creator);
        }
    }

    fn increment(&mut self, agent: &str, blocker: u32) {
        *self
            .by_agent
            .entry(agent.to_owned())
            .or_default()
            .entry(blocker)
            .or_insert(0) += 1;
    }

    fn decrement(&mut self, agent: &str, blocker: u32) {
        let empty = if let Some(counts) = self.by_agent.get_mut(agent) {
            if let Some(count) = counts.get_mut(&blocker) {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    counts.remove(&blocker);
                }
            }
            counts.is_empty()
        } else {
            false
        };
        if empty {
            self.by_agent.remove(agent);
        }
    }

    fn refresh_agents(&mut self, touched: HashSet<String>) -> Vec<(String, Option<u32>)> {
        let mut changed = Vec::new();
        for agent in touched {
            let next = self
                .by_agent
                .get(&agent)
                .and_then(|counts| counts.keys().next().copied());
            let prev = self.current.get(&agent).copied();
            if next != prev {
                match next {
                    Some(blocker) => {
                        self.current.insert(agent.clone(), blocker);
                    }
                    None => {
                        self.current.remove(&agent);
                    }
                }
                changed.push((agent, next));
            }
        }
        changed
    }
}

/// Tell `agents` what its Agents wait on at start and incrementally on each Todo event. `read`
/// lists the Todos only at startup and after a lagged receiver; live Todo events list no Todo.
pub async fn keep<F, Fut>(mut events: rpc::Live, agents: Arc<agents::Agents>, read: F)
where
    F: Fn() -> Fut,
    Fut: Future<Output = Option<Vec<Todo>>>,
{
    let mut fold = match read().await {
        Some(todos) => {
            let fold = WaitFold::seed(&todos);
            agents.set_waits(fold.waits().clone());
            fold
        }
        None => WaitFold::default(),
    };
    loop {
        match events.recv().await {
            Ok(event) => {
                for (agent, wait) in fold.apply(&event.data) {
                    agents.set_wait(&agent, wait);
                }
            }
            Err(RecvError::Lagged(_)) => {
                if let Some(todos) = read().await {
                    fold = WaitFold::seed(&todos);
                    agents.set_waits(fold.waits().clone());
                }
            }
            Err(RecvError::Closed) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use contracts::Actor;

    use super::*;

    fn todo(id: u32, creator: &str, done: bool, blockers: &[u32]) -> Todo {
        Todo {
            id,
            title: format!("todo {id}"),
            body: String::new(),
            revision: 1,
            done,
            blockers: blockers.to_vec(),
            blocked: false,
            created_at: 0,
            updated_at: 0,
            creator: Actor {
                kind: ActorKind::Agent,
                id: creator.into(),
                parent: None,
            },
            home: None,
            owner: None,
            refs: vec![],
            priority: None,
            handling: None,
            pr: None,
            pr_closes: true,
            metric: None,
            kill_on: None,
        }
    }

    fn derived(mut todos: Vec<Todo>) -> Vec<Todo> {
        let open: Vec<u32> = todos.iter().filter(|t| !t.done).map(|t| t.id).collect();
        for todo in &mut todos {
            todo.blocked = todo.blockers.iter().any(|id| open.contains(id));
        }
        todos
    }

    #[test]
    fn a33_the_label_names_the_lowest_open_blocker() {
        let todos = derived(vec![
            todo(1, "x", true, &[]),
            todo(2, "x", false, &[]),
            todo(3, "x", false, &[]),
            todo(4, "a", false, &[3, 2, 1]),
            todo(5, "a", false, &[3]),
            todo(6, "b", false, &[]),
        ]);
        let waits = waits(&todos);
        assert_eq!(waits.get("a"), Some(&2));
        assert_eq!(waits.get("b"), None);
    }

    #[test]
    fn a33_a_done_or_deleted_todo_waits_on_nothing() {
        let done = derived(vec![todo(1, "x", false, &[]), todo(2, "a", true, &[1])]);
        assert!(waits(&done).is_empty());
        let deleted = derived(vec![todo(2, "a", false, &[1])]);
        assert!(waits(&deleted).is_empty());
    }
}
