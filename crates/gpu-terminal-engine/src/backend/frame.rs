use gpu_renderer::CursorStyle;

use super::GhosttyBackend;
use crate::frame_bridge::FrameBridge;
use crate::{EngineError, FrameSnapshot, theme};

impl GhosttyBackend {
    pub fn frame(&mut self) -> Result<FrameSnapshot, EngineError> {
        let theme = theme::renderer_theme(&self.theme);
        let snapshot = self
            .bridge
            .snapshot(self.view.terminal_mut(), &theme, &self.tracker)?;
        Ok(self.unfocused_cursor_hollow(snapshot))
    }

    fn unfocused_cursor_hollow(&self, mut snapshot: FrameSnapshot) -> FrameSnapshot {
        if !self.focused {
            snapshot.cursor.style = CursorStyle::Hollow;
        }
        snapshot
    }

    pub(crate) fn frame_with(
        &mut self,
        bridge: &mut FrameBridge,
    ) -> Result<FrameSnapshot, EngineError> {
        let theme = theme::renderer_theme(&self.theme);
        let snapshot = bridge.snapshot(self.view.terminal_mut(), &theme, &self.tracker)?;
        Ok(self.unfocused_cursor_hollow(snapshot))
    }

    pub(crate) fn frame_with_gutter(
        &mut self,
        bridge: &mut FrameBridge,
    ) -> Result<FrameSnapshot, EngineError> {
        let theme = theme::renderer_theme(&self.theme);
        let snapshot =
            bridge.snapshot_with_gutter(self.view.terminal_mut(), &theme, &self.tracker)?;
        Ok(self.unfocused_cursor_hollow(snapshot))
    }
}
