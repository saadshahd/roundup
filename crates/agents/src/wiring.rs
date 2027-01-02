use super::*;

pub struct Naming {
    pub automatic_renaming: bool,
    pub guide: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Delivery {
    Sent(u32),
    Refused,
}

#[async_trait]
pub trait Wiring: Send + Sync {
    fn naming(&self) -> Result<Naming, RpcError>;

    fn automatic_reports(&self) -> Result<bool, RpcError>;

    async fn context(&self, nodes: Vec<RailNode>, id: String) -> Result<Option<String>, RpcError>;

    async fn coordinate(&self, from: Actor, id: String, text: String)
    -> Result<Delivery, RpcError>;

    async fn withdraw_first_order(&self, id: String) -> Result<(), RpcError>;

    async fn inbox_listening(&self, id: String) -> bool;

    async fn hand_over_todos(&self, by: Actor, from: String, to: String) -> Result<(), RpcError>;

    fn engines_off(&self) -> Result<Vec<String>, RpcError>;

    fn set_engine_off(&self, engine: &str, off: bool) -> Result<(), RpcError>;

    fn engine_order(&self) -> Result<Vec<String>, RpcError>;

    fn set_engine_order(&self, order: &[String]) -> Result<(), RpcError>;

    fn note_start(&self, engine: &str, at: i64) -> Result<(), RpcError>;

    fn starts_since(&self, since: i64) -> Result<Vec<(String, u32)>, RpcError>;

    fn counting_since(&self) -> Result<Option<i64>, RpcError>;

    fn pad_waits(&self, text: &str) -> Option<String>;
}

#[cfg(any(test, feature = "test-support"))]
#[derive(Default)]
pub struct Quiet {
    renaming: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
    guide: Option<String>,
    context: Option<Arc<dyn Fn() -> String + Send + Sync>>,
    inbox: Option<Arc<dyn Fn(String, String) + Send + Sync>>,
    withdrawn: Option<Arc<dyn Fn(String) + Send + Sync>>,
    todos: Option<Arc<dyn Fn(String, String) + Send + Sync>>,
    noting: Option<Arc<dyn Fn() + Send + Sync>>,
    off: std::sync::Mutex<Vec<String>>,
    order: std::sync::Mutex<Vec<String>>,
    starts: std::sync::Mutex<Vec<(String, i64)>>,
}

#[cfg(any(test, feature = "test-support"))]
impl Quiet {
    #[must_use]
    pub fn with_renaming(mut self, read: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        self.renaming = Some(Arc::new(read));
        self
    }

    #[must_use]
    pub fn with_guide(mut self, guide: &str) -> Self {
        self.guide = Some(guide.to_owned());
        self
    }

    #[must_use]
    pub fn with_context(mut self, text: impl Fn() -> String + Send + Sync + 'static) -> Self {
        self.context = Some(Arc::new(text));
        self
    }

    #[must_use]
    pub fn with_inbox(mut self, inbox: impl Fn(String, String) + Send + Sync + 'static) -> Self {
        self.inbox = Some(Arc::new(inbox));
        self
    }

    #[must_use]
    pub fn with_withdrawn(mut self, withdrawn: impl Fn(String) + Send + Sync + 'static) -> Self {
        self.withdrawn = Some(Arc::new(withdrawn));
        self
    }

    #[must_use]
    pub fn with_todos(mut self, todos: impl Fn(String, String) + Send + Sync + 'static) -> Self {
        self.todos = Some(Arc::new(todos));
        self
    }

    #[must_use]
    pub fn with_noting(mut self, noting: impl Fn() + Send + Sync + 'static) -> Self {
        self.noting = Some(Arc::new(noting));
        self
    }

    #[must_use]
    pub fn shared(self) -> Arc<dyn Wiring> {
        Arc::new(self)
    }
}

#[cfg(any(test, feature = "test-support"))]
#[async_trait]
impl Wiring for Quiet {
    fn naming(&self) -> Result<Naming, RpcError> {
        Ok(Naming {
            automatic_renaming: self.renaming.as_ref().is_none_or(|read| read()),
            guide: self.guide.clone(),
        })
    }

    fn automatic_reports(&self) -> Result<bool, RpcError> {
        Ok(false)
    }

    async fn context(&self, _: Vec<RailNode>, _: String) -> Result<Option<String>, RpcError> {
        Ok(self.context.as_ref().map(|text| text()))
    }

    async fn coordinate(&self, _: Actor, id: String, text: String) -> Result<Delivery, RpcError> {
        Ok(match &self.inbox {
            Some(inbox) => {
                inbox(id, text);
                Delivery::Sent(0)
            }
            None => Delivery::Refused,
        })
    }

    async fn withdraw_first_order(&self, id: String) -> Result<(), RpcError> {
        if let Some(withdrawn) = &self.withdrawn {
            withdrawn(id);
        }
        Ok(())
    }

    async fn inbox_listening(&self, _: String) -> bool {
        true
    }

    async fn hand_over_todos(&self, _: Actor, from: String, to: String) -> Result<(), RpcError> {
        if let Some(todos) = &self.todos {
            todos(from, to);
        }
        Ok(())
    }

    fn engines_off(&self) -> Result<Vec<String>, RpcError> {
        Ok(self
            .off
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone())
    }

    fn set_engine_off(&self, engine: &str, off: bool) -> Result<(), RpcError> {
        let mut kept = self
            .off
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        kept.retain(|own| own != engine);
        if off {
            kept.push(engine.to_owned());
        }
        Ok(())
    }

    fn engine_order(&self) -> Result<Vec<String>, RpcError> {
        Ok(self
            .order
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone())
    }

    fn set_engine_order(&self, order: &[String]) -> Result<(), RpcError> {
        *self
            .order
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = order.to_vec();
        Ok(())
    }

    fn note_start(&self, engine: &str, at: i64) -> Result<(), RpcError> {
        if let Some(noting) = &self.noting {
            noting();
        }
        self.starts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push((engine.to_owned(), at));
        Ok(())
    }

    fn starts_since(&self, since: i64) -> Result<Vec<(String, u32)>, RpcError> {
        let starts = self
            .starts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut counts: Vec<(String, u32)> = Vec::new();
        for (engine, _) in starts.iter().filter(|(_, at)| *at >= since) {
            match counts.iter_mut().find(|(own, _)| own == engine) {
                Some((_, count)) => *count += 1,
                None => counts.push((engine.clone(), 1)),
            }
        }
        Ok(counts)
    }

    fn counting_since(&self) -> Result<Option<i64>, RpcError> {
        Ok(None)
    }

    fn pad_waits(&self, _: &str) -> Option<String> {
        None
    }
}
