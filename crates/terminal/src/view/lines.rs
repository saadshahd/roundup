use ghostty_vt::{PointCoord, PointTag, Screen, Terminal, TrackedGridRef};

#[derive(Default)]
pub(crate) struct Lines {
    dropped: u64,
    last_kept: Option<(TrackedGridRef, u64)>,
}

impl Lines {
    pub(crate) fn first(&self) -> u64 {
        self.dropped
    }

    pub(crate) fn live(&self, terminal: &Terminal) -> u64 {
        if terminal.active_screen() == Ok(Screen::Primary) {
            self.dropped + terminal.scrollback_rows().unwrap_or(0) as u64
        } else {
            self.last_kept
                .as_ref()
                .map_or(self.dropped, |(_, line)| line + 1)
        }
    }

    pub(crate) fn settle(&mut self, terminal: &Terminal) {
        if let Some((mark, line)) = &self.last_kept {
            let dropped = match row_of(mark) {
                Some(row) => line.saturating_sub(row),
                None => line + 1,
            };
            self.dropped = self.dropped.max(dropped);
        }
        if terminal.active_screen() == Ok(Screen::Primary) {
            self.mark(terminal);
        }
    }

    pub(crate) fn rewrapped(&mut self) {
        if let Some((mark, line)) = &mut self.last_kept
            && let Some(row) = row_of(mark)
        {
            *line = self.dropped + row;
        }
    }

    fn mark(&mut self, terminal: &Terminal) {
        let row = terminal.scrollback_rows().unwrap_or(0).checked_sub(1);
        let Some(row) = row.and_then(|row| u32::try_from(row).ok()) else {
            self.last_kept = None;
            return;
        };
        let line = self.dropped + u64::from(row);
        let at = PointCoord { x: 0, y: row };
        self.last_kept = match self.last_kept.take() {
            Some((mut mark, _)) => mark
                .set(terminal, PointTag::Screen, at)
                .is_ok()
                .then_some((mark, line)),
            None => terminal
                .tracked_grid_ref(PointTag::Screen, at)
                .ok()
                .map(|mark| (mark, line)),
        };
    }
}

pub(crate) fn row_of(mark: &TrackedGridRef) -> Option<u64> {
    mark.point(PointTag::Screen).map(|at| u64::from(at.y))
}
