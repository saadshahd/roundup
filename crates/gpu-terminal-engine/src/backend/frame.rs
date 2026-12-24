use std::time::{Duration, Instant};

use gpu_renderer::CursorStyle;
use gpu_terminal_host::contract::Screen;

use super::GhosttyBackend;
use crate::cursor_blink::Surroundings;
use crate::frame_bridge::FrameBridge;
use crate::{EngineError, FrameSnapshot, theme};

impl GhosttyBackend {
    pub fn frame(&mut self) -> Result<FrameSnapshot, EngineError> {
        self.end_replaced_highlight();
        let theme = theme::renderer_theme(&self.theme);
        let snapshot = self
            .bridge
            .snapshot(self.view.terminal_mut(), &theme, &self.tracker)?;
        let mut snapshot = self.unattended_cursor_hollow(snapshot);
        self.blink.running = self.attended()
            && !self.surroundings.reduce_motion
            && snapshot.cursor.visible
            && self.bridge.cursor_blinks();
        if self.blink.running {
            snapshot.cursor.visible = self.blink.lit(Instant::now());
        }
        Ok(snapshot)
    }

    pub fn set_surroundings(&mut self, surroundings: Surroundings) {
        if surroundings.window_active && !self.surroundings.window_active {
            self.blink.restart(Instant::now());
        }
        self.surroundings = surroundings;
    }

    pub fn keep_cursor_lit(&mut self) -> bool {
        self.blink.restart(Instant::now())
    }

    #[must_use]
    pub fn redraw_in(&self) -> Option<Duration> {
        let blink = self.blink.next_change(Instant::now());
        self.hold_left().into_iter().chain(blink).min()
    }

    fn attended(&self) -> bool {
        self.focused && self.surroundings.window_active
    }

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

    fn unattended_cursor_hollow(&self, mut snapshot: FrameSnapshot) -> FrameSnapshot {
        if !self.attended() {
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
        Ok(self.unattended_cursor_hollow(snapshot))
    }

    pub(crate) fn frame_with_gutter(
        &mut self,
        bridge: &mut FrameBridge,
    ) -> Result<FrameSnapshot, EngineError> {
        let theme = theme::renderer_theme(&self.theme);
        let snapshot =
            bridge.snapshot_with_gutter(self.view.terminal_mut(), &theme, &self.tracker)?;
        Ok(self.unattended_cursor_hollow(snapshot))
    }
}
