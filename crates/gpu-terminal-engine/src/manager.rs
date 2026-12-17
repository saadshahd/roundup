use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};

use crate::EngineError;
use crate::session::GpuTerminalSession;

#[derive(Default)]
pub struct GpuTerminalManager {
    sessions: RwLock<HashMap<String, Arc<Mutex<GpuTerminalSession>>>>,
}

impl GpuTerminalManager {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(
        &self,
        terminal_id: impl Into<String>,
        session: GpuTerminalSession,
    ) -> Result<Arc<Mutex<GpuTerminalSession>>, EngineError> {
        let entry = Arc::new(Mutex::new(session));
        self.sessions
            .write()
            .map_err(|e| EngineError::LockPoisoned(e.to_string()))?
            .insert(terminal_id.into(), Arc::clone(&entry));
        Ok(entry)
    }

    pub fn with_session<R>(
        &self,
        terminal_id: &str,
        f: impl FnOnce(&mut GpuTerminalSession) -> R,
    ) -> Result<R, EngineError> {
        let handle = self
            .sessions
            .read()
            .map_err(|e| EngineError::LockPoisoned(e.to_string()))?
            .get(terminal_id)
            .cloned()
            .ok_or_else(|| EngineError::NotFound(terminal_id.to_owned()))?;
        let mut guard = handle
            .lock()
            .map_err(|e| EngineError::LockPoisoned(e.to_string()))?;
        Ok(f(&mut guard))
    }

    pub fn remove(&self, terminal_id: &str) -> Result<bool, EngineError> {
        Ok(self
            .sessions
            .write()
            .map_err(|e| EngineError::LockPoisoned(e.to_string()))?
            .remove(terminal_id)
            .is_some())
    }

    pub fn len(&self) -> Result<usize, EngineError> {
        Ok(self
            .sessions
            .read()
            .map_err(|e| EngineError::LockPoisoned(e.to_string()))?
            .len())
    }

    pub fn is_empty(&self) -> Result<bool, EngineError> {
        Ok(self.len()? == 0)
    }
}
