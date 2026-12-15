//! `GpuTerminalManager`: thread-safe multi-terminal registry keyed by `terminal_id`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};

use gpu_renderer::FontConfig;
use gpu_terminal_host::contract::ThemePalette;

use crate::EngineError;
use crate::session::GpuTerminalSession;

/// Thread-safe registry of live [`GpuTerminalSession`] instances keyed by `terminal_id`.
///
/// Designed for Tauri managed state (`app.manage(GpuTerminalManager::new())`):
/// the outer `RwLock` allows concurrent access to independent terminals while each
/// session carries its own fine-grained `Mutex`.
#[derive(Default)]
pub struct GpuTerminalManager {
    sessions: RwLock<HashMap<String, Arc<Mutex<GpuTerminalSession>>>>,
}

impl GpuTerminalManager {
    /// Create an empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Register an existing session under `terminal_id`, replacing any prior entry.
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

    /// Create and register a new headless session under `terminal_id`.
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

    /// Look up a session handle by `terminal_id`.
    #[must_use]
    pub fn get(&self, terminal_id: &str) -> Option<Arc<Mutex<GpuTerminalSession>>> {
        self.sessions
            .read()
            .ok()
            .and_then(|map| map.get(terminal_id).cloned())
    }

    /// Run a closure with exclusive mutable access to the named session.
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

    /// Remove and return a session by `terminal_id`.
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

    /// Return all currently registered terminal IDs.
    #[must_use]
    pub fn ids(&self) -> Vec<String> {
        self.sessions
            .read()
            .map(|map| map.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// Number of active sessions in the registry.
    #[must_use]
    pub fn len(&self) -> usize {
        self.sessions.read().map(|map| map.len()).unwrap_or(0)
    }

    /// Whether the registry holds no sessions.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
