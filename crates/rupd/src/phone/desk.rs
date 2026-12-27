use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use async_trait::async_trait;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use contracts::agent::RailNode;
use contracts::common::Kind;
use contracts::phone::PhoneOpen;
use parking_lot::Mutex;
use rpc::RpcError;
use serde::Serialize;

use super::access::Access;
use super::hub::Hub;

#[async_trait]
pub(crate) trait Seam: Send + Sync {
    async fn tree(&self) -> Result<Vec<RailNode>, RpcError>;
    async fn write(&self, terminal: &str, bytes: &[u8]) -> Result<(), RpcError>;
    async fn size(&self, terminal: &str) -> Result<(u16, u16), RpcError>;
    async fn resize(&self, terminal: &str, cols: u16, rows: u16) -> Result<(), RpcError>;
    async fn snapshot(&self, terminal: &str) -> Result<contracts::terminal::Snapshot, RpcError>;
    async fn start(&self, prompt: &str) -> Result<RailNode, RpcError>;
    async fn view(&self, terminal: &str) -> Result<Box<dyn super::hub::View>, RpcError> {
        Err(RpcError::not_found(format!("terminal {terminal}")))
    }
}

pub(crate) struct Project {
    pub(crate) name: String,
    pub(crate) seam: Arc<dyn Seam>,
}

pub(crate) trait Others: Send + Sync {
    fn projects(&self) -> Vec<Project>;
}

#[cfg(test)]
struct Alone;

#[cfg(test)]
impl Others for Alone {
    fn projects(&self) -> Vec<Project> {
        Vec::new()
    }
}

pub(crate) type Hidden = Arc<dyn Fn(&str) -> bool + Send + Sync>;

#[derive(Debug)]
pub(crate) enum Refusal {
    NotAllowed,
    Gone,
    Failed,
}

impl From<RpcError> for Refusal {
    fn from(_: RpcError) -> Self {
        Self::Failed
    }
}

#[derive(Serialize)]
pub(crate) struct Row {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) label: String,
    pub(crate) waited_ms: i64,
}

#[derive(Serialize)]
pub(crate) struct Answer {
    pub(crate) name: String,
    pub(crate) at: i64,
}

#[derive(Serialize)]
pub(crate) struct Group {
    pub(crate) project: String,
    pub(crate) waiting: Vec<Row>,
    pub(crate) working: usize,
}

#[derive(Serialize)]
pub(crate) struct Listing {
    pub(crate) projects: Vec<Group>,
    pub(crate) last_answer: Option<Answer>,
}

#[derive(Serialize)]
pub(crate) struct Started {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) terminal: String,
}

struct Sizing {
    app: (u16, u16),
    phones: HashSet<u32>,
    latest: Option<u32>,
}

struct View {
    seam: Arc<dyn Seam>,
    size: (u16, u16),
    terminal: String,
    agent: String,
    name: String,
}

pub(crate) const ENDED: &str = "The Mac ended this session";

#[derive(Default)]
struct State {
    done: HashMap<String, (String, String)>,
    started: HashMap<u32, HashSet<String>>,
    views: HashMap<u32, View>,
    sizes: HashMap<String, Sizing>,
    last_answer: Option<(String, i64)>,
}

pub(crate) struct Desk {
    project: String,
    seam: Arc<dyn Seam>,
    others: Arc<dyn Others>,
    hub: Arc<Hub>,
    access: Arc<Access>,
    hidden: Hidden,
    state: Mutex<State>,
}

pub(crate) fn now_ms() -> i64 {
    i64::try_from(time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000)
        .unwrap_or(i64::MAX)
}

pub(crate) fn key_bytes(name: &str) -> Option<&'static [u8]> {
    Some(match name {
        "Esc" => b"\x1b",
        "Tab" => b"\t",
        "Up" => b"\x1b[A",
        "Down" => b"\x1b[B",
        "Right" => b"\x1b[C",
        "Left" => b"\x1b[D",
        "Ctrl-C" => b"\x03",
        "Enter" => b"\r",
        _ => return None,
    })
}

fn revision(node: &RailNode) -> (String, String) {
    let part = |ordinal: Option<contracts::agent::Ordinal>| {
        ordinal.map_or_else(String::new, |ordinal| ordinal.to_string())
    };
    (part(node.attempt()), part(node.status_revision()))
}

impl Desk {
    #[cfg(test)]
    pub(crate) fn new(
        project: &str,
        seam: Arc<dyn Seam>,
        hub: Arc<Hub>,
        access: Arc<Access>,
        hidden: Hidden,
    ) -> Arc<Self> {
        Self::among(project, seam, Arc::new(Alone), hub, access, hidden)
    }

    pub(crate) fn among(
        project: &str,
        seam: Arc<dyn Seam>,
        others: Arc<dyn Others>,
        hub: Arc<Hub>,
        access: Arc<Access>,
        hidden: Hidden,
    ) -> Arc<Self> {
        Arc::new(Self {
            project: project.to_owned(),
            seam,
            others,
            hub,
            access,
            hidden,
            state: Mutex::default(),
        })
    }

    fn waiting(&self, node: &RailNode) -> bool {
        node.status().is_some_and(|s| s.kind == Kind::NeedsYou)
            && !self
                .state
                .lock()
                .done
                .get(&node.id)
                .is_some_and(|d| *d == revision(node))
    }

    fn projects(&self) -> Vec<Project> {
        let mut all = vec![Project {
            name: self.project.clone(),
            seam: Arc::clone(&self.seam),
        }];
        all.extend(self.others.projects());
        all
    }

    async fn agent(&self, id: &str) -> Result<(RailNode, Arc<dyn Seam>), Refusal> {
        for (at, project) in self.projects().into_iter().enumerate() {
            let tree = match project.seam.tree().await {
                Ok(tree) => tree,
                Err(err) if at == 0 => return Err(err.into()),
                Err(_) => continue,
            };
            let found = tree.into_iter().find(|node| {
                node.id == id
                    && node.kind() == contracts::agent::NodeKind::Agent
                    && (at > 0 || !(self.hidden)(&node.id))
            });
            if let Some(node) = found {
                return Ok((node, project.seam));
            }
        }
        Err(Refusal::Gone)
    }

    pub(crate) async fn list(&self, now_ms: i64) -> Result<Listing, RpcError> {
        let mut projects = Vec::new();
        for (at, project) in self.projects().into_iter().enumerate() {
            let tree = match project.seam.tree().await {
                Ok(tree) => tree,
                Err(err) if at == 0 => return Err(err),
                Err(_) => continue,
            };
            let mut waiting = Vec::new();
            let mut working = 0;
            for node in tree {
                if node.kind() != contracts::agent::NodeKind::Agent
                    || (at == 0 && (self.hidden)(&node.id))
                {
                    continue;
                }
                let Some(status) = node.status() else {
                    continue;
                };
                if status.kind == Kind::Working {
                    working += 1;
                } else if self.waiting(&node) {
                    waiting.push((
                        status.since,
                        Row {
                            id: node.id.clone(),
                            name: node.name.clone(),
                            label: status.label.clone(),
                            waited_ms: now_ms.saturating_sub(status.since),
                        },
                    ));
                }
            }
            waiting.sort_by_key(|(since, _)| *since);
            projects.push(Group {
                project: project.name,
                waiting: waiting.into_iter().map(|(_, row)| row).collect(),
                working,
            });
        }
        let last_answer = self
            .state
            .lock()
            .last_answer
            .clone()
            .map(|(name, at)| Answer { name, at });
        Ok(Listing {
            projects,
            last_answer,
        })
    }

    pub(crate) async fn open(
        &self,
        phone: u32,
        agent: &str,
        cols: u16,
        rows: u16,
    ) -> Result<String, Refusal> {
        let (node, seam) = self.agent(agent).await?;
        let mine = {
            let state = self.state.lock();
            state
                .started
                .get(&phone)
                .is_some_and(|started| started.contains(agent))
                || state
                    .views
                    .get(&phone)
                    .is_some_and(|view| view.agent == agent)
        };
        if !mine && !self.waiting(&node) {
            return Err(Refusal::NotAllowed);
        }
        let terminal = node.terminal_id().ok_or(Refusal::Gone)?;
        self.close(phone).await;
        let kept = self
            .state
            .lock()
            .sizes
            .get(&terminal)
            .map(|sizing| sizing.app);
        let app = match kept {
            Some(app) => app,
            None => seam.size(&terminal).await?,
        };
        self.draw(phone, &terminal, &*seam, (cols, rows)).await?;
        {
            let mut state = self.state.lock();
            let sizing = state.sizes.entry(terminal.clone()).or_insert(Sizing {
                app,
                phones: HashSet::new(),
                latest: None,
            });
            sizing.phones.insert(phone);
            sizing.latest = Some(phone);
            state.views.insert(
                phone,
                View {
                    seam,
                    size: (cols, rows),
                    terminal: terminal.clone(),
                    agent: node.id.clone(),
                    name: node.name.clone(),
                },
            );
        }
        self.access.set_open(
            phone,
            Some(PhoneOpen {
                agent: node.id.clone(),
                name: node.name.clone(),
            }),
        );
        Ok(terminal)
    }

    async fn draw(
        &self,
        phone: u32,
        terminal: &str,
        seam: &dyn Seam,
        (cols, rows): (u16, u16),
    ) -> Result<(), Refusal> {
        if self.hub.has_views() {
            if !self.hub.is_connected(phone) {
                return Err(Refusal::Gone);
            }
            let view = seam.view(terminal).await?;
            seam.resize(terminal, cols, rows).await?;
            self.hub.show(phone, terminal, view);
            return Ok(());
        }
        if !self.hub.open(phone, terminal) {
            return Err(Refusal::Gone);
        }
        if let Err(err) = seam.resize(terminal, cols, rows).await {
            self.hub.close(phone, terminal);
            return Err(err.into());
        }
        let screen = seam
            .snapshot(terminal)
            .await
            .ok()
            .and_then(|snap| Some((snap.after, STANDARD.decode(snap.data).ok()?)));
        self.hub.draw(
            phone,
            terminal,
            screen
                .as_ref()
                .map(|(after, data)| (*after, data.as_slice())),
        );
        Ok(())
    }

    pub(crate) async fn close(&self, phone: u32) {
        let (view, resize) = {
            let mut state = self.state.lock();
            let Some(view) = state.views.remove(&phone) else {
                drop(state);
                self.access.set_open(phone, None);
                return;
            };
            let State { views, sizes, .. } = &mut *state;
            let mut resize = None;
            if let Some(sizing) = sizes.get_mut(&view.terminal) {
                sizing.phones.remove(&phone);
                if sizing.phones.is_empty() {
                    resize = Some(sizing.app);
                } else if sizing.latest == Some(phone) {
                    let next = sizing.phones.iter().min().copied();
                    sizing.latest = next;
                    resize = next.and_then(|next| views.get(&next)).map(|next| next.size);
                }
            }
            if resize.is_some()
                && sizes
                    .get(&view.terminal)
                    .is_some_and(|s| s.phones.is_empty())
            {
                sizes.remove(&view.terminal);
            }
            (view, resize)
        };
        self.hub.close(phone, &view.terminal);
        self.access.set_open(phone, None);
        if let Some((cols, rows)) = resize {
            let _ = view.seam.resize(&view.terminal, cols, rows).await;
        }
    }

    pub(crate) fn drop_unviewed(&self) {
        let viewed: Vec<u32> = self.state.lock().views.keys().copied().collect();
        for phone in self.access.phones() {
            if phone.open.is_some() && !viewed.contains(&phone.id) {
                self.access.set_open(phone.id, None);
            }
        }
    }

    pub(crate) async fn app_resized(
        &self,
        terminal: &str,
        cols: u16,
        rows: u16,
    ) -> Result<(), RpcError> {
        let kept = {
            let mut state = self.state.lock();
            let sizing = self.here(&mut state, terminal);
            sizing.map(|sizing| {
                sizing.app = (cols, rows);
                sizing.latest.is_some()
            })
        };
        if kept == Some(true) {
            return Ok(());
        }
        self.seam.resize(terminal, cols, rows).await
    }

    pub(crate) async fn app_typed(&self, terminal: &str) {
        let wanted = {
            let mut state = self.state.lock();
            self.here(&mut state, terminal)
                .and_then(|sizing| sizing.latest.take().map(|_| sizing.app))
        };
        if let Some((cols, rows)) = wanted {
            let _ = self.seam.resize(terminal, cols, rows).await;
        }
    }

    fn here<'a>(&self, state: &'a mut State, terminal: &str) -> Option<&'a mut Sizing> {
        let ours = state.views.values().any(|view| {
            view.terminal == terminal
                && std::ptr::addr_eq(Arc::as_ptr(&view.seam), Arc::as_ptr(&self.seam))
        });
        if ours {
            state.sizes.get_mut(terminal)
        } else {
            None
        }
    }

    pub(crate) async fn end(&self, phone: u32) -> bool {
        if !self.state.lock().views.contains_key(&phone) {
            return false;
        }
        self.hub.tell_ended(phone, ENDED);
        self.close(phone).await;
        true
    }

    pub(crate) async fn end_hidden(&self) {
        let views: Vec<(u32, String, Arc<dyn Seam>)> = self
            .state
            .lock()
            .views
            .iter()
            .map(|(phone, view)| (*phone, view.agent.clone(), Arc::clone(&view.seam)))
            .collect();
        for (phone, agent, seam) in views {
            let gone = (self.hidden)(&agent)
                || seam
                    .tree()
                    .await
                    .is_ok_and(|tree| !tree.iter().any(|node| node.id == agent));
            if gone {
                self.end(phone).await;
            }
        }
    }

    pub(crate) async fn follow_restarts(&self) {
        let views: Vec<(u32, String, String, Arc<dyn Seam>)> = self
            .state
            .lock()
            .views
            .iter()
            .map(|(phone, view)| {
                (
                    *phone,
                    view.agent.clone(),
                    view.terminal.clone(),
                    Arc::clone(&view.seam),
                )
            })
            .collect();
        for (phone, agent, terminal, seam) in views {
            let Ok(tree) = seam.tree().await else {
                continue;
            };
            let current = tree
                .iter()
                .find(|node| node.id == agent)
                .and_then(RailNode::terminal_id);
            if current.is_some_and(|current| current != terminal) {
                self.hub.tell_moved(phone);
            }
        }
    }

    pub(crate) fn looking(&self) -> Vec<(u32, String)> {
        let mut looking: Vec<_> = self
            .state
            .lock()
            .views
            .iter()
            .map(|(phone, view)| (*phone, view.agent.clone()))
            .collect();
        looking.sort();
        looking
    }

    pub(crate) async fn write(&self, phone: u32, bytes: &[u8]) -> Result<(), Refusal> {
        let (seam, terminal, name) = {
            let state = self.state.lock();
            let view = state.views.get(&phone).ok_or(Refusal::Gone)?;
            (
                Arc::clone(&view.seam),
                view.terminal.clone(),
                view.name.clone(),
            )
        };
        self.retake(phone).await;
        seam.write(&terminal, bytes).await?;
        self.state.lock().last_answer = Some((name, now_ms()));
        Ok(())
    }

    async fn retake(&self, phone: u32) {
        let retake = {
            let mut state = self.state.lock();
            let State { views, sizes, .. } = &mut *state;
            views.get(&phone).and_then(|view| {
                let sizing = sizes.get_mut(&view.terminal)?;
                (sizing.latest != Some(phone)).then(|| {
                    sizing.latest = Some(phone);
                    (Arc::clone(&view.seam), view.terminal.clone(), view.size)
                })
            })
        };
        if let Some((seam, terminal, (cols, rows))) = retake {
            let _ = seam.resize(&terminal, cols, rows).await;
        }
    }

    pub(crate) async fn mark_done(&self, agent: &str) -> Result<(), Refusal> {
        let (node, _) = self.agent(agent).await?;
        if !node.status().is_some_and(|s| s.kind == Kind::NeedsYou) {
            return Err(Refusal::NotAllowed);
        }
        self.state
            .lock()
            .done
            .insert(node.id.clone(), revision(&node));
        Ok(())
    }

    pub(crate) fn undo(&self, agent: &str) {
        self.state.lock().done.remove(agent);
    }

    pub(crate) async fn start(
        &self,
        phone: u32,
        project: &str,
        prompt: &str,
        cols: u16,
        rows: u16,
    ) -> Result<Started, Refusal> {
        let seam = self
            .projects()
            .into_iter()
            .find(|candidate| candidate.name == project)
            .map(|found| found.seam)
            .ok_or(Refusal::Gone)?;
        if prompt.trim().is_empty() {
            return Err(Refusal::NotAllowed);
        }
        let node = seam.start(prompt).await?;
        self.state
            .lock()
            .started
            .entry(phone)
            .or_default()
            .insert(node.id.clone());
        let terminal = self.open(phone, &node.id, cols, rows).await?;
        Ok(Started {
            id: node.id.clone(),
            name: node.name.clone(),
            terminal,
        })
    }
}
