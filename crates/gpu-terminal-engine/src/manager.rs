use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};

use gpu_renderer::FontConfig;
use gpu_terminal_host::contract::ThemePalette;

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
        let id = terminal_id.into();
        let entry = Arc::new(Mutex::new(session));
        let mut map = self
            .sessions
            .write()
            .map_err(|e| EngineError::LockPoisoned(e.to_string()))?;
        map.insert(id, Arc::clone(&entry));
        Ok(entry)
    }

    pub fn create_headless(
        &self,
        terminal_id: impl Into<String>,
        cols: u16,
        rows: u16,
        font: FontConfig,
        theme: ThemePalette,
    ) -> Result<Arc<Mutex<GpuTerminalSession>>, EngineError> {
        let session = GpuTerminalSession::new_headless(cols, rows, font, theme)?;
        self.insert(terminal_id, session)
    }

    #[must_use]
    pub fn get(&self, terminal_id: &str) -> Option<Arc<Mutex<GpuTerminalSession>>> {
        self.sessions
            .read()
            .ok()
            .and_then(|map| map.get(terminal_id).cloned())
    }

    pub fn with_session<R>(
        &self,
        terminal_id: &str,
        f: impl FnOnce(&mut GpuTerminalSession) -> R,
    ) -> Result<R, EngineError> {
        let handle = self
            .get(terminal_id)
            .ok_or_else(|| EngineError::NotFound(terminal_id.to_owned()))?;
        let mut guard = handle
            .lock()
            .map_err(|e| EngineError::LockPoisoned(e.to_string()))?;
        Ok(f(&mut guard))
    }

    pub fn remove(
        &self,
        terminal_id: &str,
    ) -> Result<Option<Arc<Mutex<GpuTerminalSession>>>, EngineError> {
        let mut map = self
            .sessions
            .write()
            .map_err(|e| EngineError::LockPoisoned(e.to_string()))?;
        Ok(map.remove(terminal_id))
    }

    #[must_use]
    pub fn ids(&self) -> Vec<String> {
        self.sessions
            .read()
            .map(|map| map.keys().cloned().collect())
            .unwrap_or_default()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.sessions.read().map(|map| map.len()).unwrap_or(0)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
