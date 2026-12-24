use std::sync::Arc;
use std::time::{Duration, Instant};

use ghostty_vt::{Cursor, Mode, RenderHold, RenderState, Terminal};
use parking_lot::{Mutex, MutexGuard};

use crate::EngineError;

const HOLD_LIMIT: Duration = Duration::from_secs(1);

pub(crate) struct Captured {
    pub(crate) state: RenderState,
    hold_began: Option<Instant>,
}

impl Captured {
    pub(crate) fn refresh(&mut self, terminal: &mut Terminal) -> Result<bool, EngineError> {
        if self.hold_left().is_some_and(|left| left.is_zero()) {
            terminal.set_mode(Mode::SynchronizedOutput, false)?;
            self.hold_began = None;
        }
        if self.hold_began.is_some() {
            return Ok(true);
        }
        self.state.update(terminal)?;
        Ok(false)
    }

    fn hold_left(&self) -> Option<Duration> {
        self.hold_began
            .map(|since| HOLD_LIMIT.saturating_sub(since.elapsed()))
    }
}

#[derive(Clone)]
pub(crate) struct SettledScreen(Arc<Mutex<Captured>>);

impl SettledScreen {
    pub(crate) fn new() -> Result<Self, EngineError> {
        Ok(Self(Arc::new(Mutex::new(Captured {
            state: RenderState::new()?,
            hold_began: None,
        }))))
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, Captured> {
        self.0.lock()
    }

    pub(crate) fn on_hold(&self, hold: &RenderHold<'_>) {
        let mut captured = self.lock();
        captured.hold_began = match hold {
            RenderHold::Began(live) => captured.state.capture(live).ok().map(|()| Instant::now()),
            RenderHold::Ended => None,
        };
    }

    pub(crate) fn hold_left(&self) -> Option<Duration> {
        self.lock().hold_left()
    }

    pub(crate) fn cursor_blinks(&self) -> bool {
        let cursor = self.lock().state.cursor().ok().flatten();
        cursor.is_some_and(|cursor| cursor.blinking)
    }

    pub(crate) fn cursor_during_hold(&self) -> Option<Cursor> {
        let captured = self.lock();
        captured.hold_began?;
        captured.state.cursor().ok().flatten()
    }
}
