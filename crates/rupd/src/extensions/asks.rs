use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};

use contracts::Actor;
use contracts::extension::{By, Capability, ToExtension, Via};

use super::node::node_id;
use super::{Daemon, Host};

pub(crate) struct Modes(pub(crate) Weak<Daemon>);

#[async_trait::async_trait]
impl agents::ExtensionModes for Modes {
    fn modes(&self) -> Vec<(String, String)> {
        self.0
            .upgrade()
            .map(|daemon| daemon.extensions.modes())
            .unwrap_or_default()
    }

    async fn deliver(&self, mode: &str, text: &str, item: Option<&str>) -> Result<(), String> {
        let daemon: Arc<Daemon> = self.0.upgrade().ok_or("roundup is closing")?;
        daemon.extensions.write_ask(mode, text, item).await
    }

    async fn answer_open(&self, mode: &str, todo: &str, text: &str) -> Result<bool, String> {
        let daemon: Arc<Daemon> = self.0.upgrade().ok_or("roundup is closing")?;
        let Ok(id) = todo.parse::<u32>() else {
            return Ok(false);
        };
        let ctx = daemon.ctx(Actor::user());
        let answered = daemon
            .todos
            .answer_open(&ctx, mode, id, text)
            .await
            .map_err(|err| err.message)?;
        if answered {
            daemon.extensions.tell_notices(&daemon).await;
        }
        Ok(answered)
    }
}

impl Host {
    pub(super) fn modes(&self) -> Vec<(String, String)> {
        self.state
            .lock()
            .loaded
            .iter()
            .filter(|(_, loaded)| super::node::has_node(loaded))
            .map(|(dir, loaded)| (node_id(dir), loaded.name.clone()))
            .collect()
    }

    async fn write_ask(&self, mode: &str, text: &str, item: Option<&str>) -> Result<(), String> {
        let (name, child) = {
            let state = self.state.lock();
            let (_, loaded) = state
                .loaded
                .iter()
                .find(|(dir, _)| node_id(dir) == mode)
                .ok_or("the Extension is no longer loaded")?;
            if !loaded.granted.contains(&Capability::Asks) {
                return Err(format!(
                    "{} is not granted the asks capability",
                    loaded.name
                ));
            }
            let child = loaded
                .live
                .clone()
                .ok_or_else(|| format!("{} is not running", loaded.name))?;
            (loaded.name.clone(), child)
        };
        let id = format!(
            "a{}-{}",
            provenance::now_ms(),
            self.clicks.fetch_add(1, Ordering::Relaxed)
        );
        child
            .send(&ToExtension::Ask {
                id,
                text: text.to_owned(),
                item: item.map(str::to_owned),
                by: By::User,
                via: Via::App,
            })
            .await
            .map_err(|_| format!("{name} is not running"))
    }
}
