use std::time::Duration;

use gpu_renderer::CursorStyle;
use gpu_terminal_host::contract::Screen;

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

    /// How long the last finished frame stays on screen while the program is
    /// in the middle of a repaint; `None` when it is not.
    #[must_use]
    pub fn hold_left(&self) -> Option<Duration> {
        self.bridge.capture().hold_left()
    }

    pub(crate) fn shown_cursor(&self) -> (usize, usize) {
        self.bridge.capture().cursor_during_hold().map_or_else(
            || self.view.cursor(),
            |cursor| {
                (
                    self.view.viewport_y().saturating_add(usize::from(cursor.y)),
                    usize::from(cursor.x),
                )
            },
        )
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
