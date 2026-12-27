use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use gpu_renderer::{FontConfig, SharedGpu};
use gpu_terminal_host::contract::{Size, ThemePalette};

use crate::EngineError;
use crate::drawing::GpuTerminal;
use crate::session::GpuTerminalSession;

#[derive(Default)]
pub struct GpuTerminalManager {
    sessions: RwLock<HashMap<String, Arc<GpuTerminal>>>,
    pub(crate) gpu: SharedGpu,
}

impl GpuTerminalManager {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// `instance` returns the instance that the Terminals' surfaces are made with.
    #[must_use]
    pub fn on_instance(instance: fn() -> wgpu::Instance) -> Self {
        Self {
            gpu: SharedGpu::new(instance),
            ..Self::default()
        }
    }

    /// Builds what the first Terminal would wait for: the fonts, the device and its pipelines.
    pub fn prepare(&self) -> Result<(), EngineError> {
        Ok(self.gpu.prepare()?)
    }

    pub fn insert(
        &self,
        terminal_id: impl Into<String>,
        terminal: GpuTerminal,
    ) -> Result<Arc<GpuTerminal>, EngineError> {
        let entry = Arc::new(terminal);
        self.sessions
            .write()
            .map_err(|e| EngineError::LockPoisoned(e.to_string()))?
            .insert(terminal_id.into(), Arc::clone(&entry));
        Ok(entry)
    }

    pub fn create_headless(
        &self,
        terminal_id: impl Into<String>,
        size: Size,
        font: FontConfig,
        theme: ThemePalette,
    ) -> Result<Arc<GpuTerminal>, EngineError> {
        let terminal = GpuTerminal::new_shared(&self.gpu, size, font, theme)?;
        self.insert(terminal_id, terminal)
    }

    #[must_use]
    pub fn get(&self, terminal_id: &str) -> Option<Arc<GpuTerminal>> {
        self.sessions
            .read()
            .ok()
            .and_then(|map| map.get(terminal_id).cloned())
    }

    #[must_use]
    pub fn ids(&self) -> Vec<String> {
        self.sessions
            .read()
            .map(|map| map.keys().cloned().collect())
            .unwrap_or_default()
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
        let mut guard = handle.session();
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
