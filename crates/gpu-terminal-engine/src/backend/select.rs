use std::cmp::Ordering;

use ghostty_vt::{
    Formatter, Mods, MouseAction, MouseButton, PointCoord, PointTag, Screen as ActiveScreen,
    ScrollViewport, Selection, TrackedGridRef,
};
use gpu_terminal_host::contract::{PrintedLink, Screen};

use super::GhosttyBackend;
use crate::events::TerminalEngineEvent;

const LINK_DRAG_THRESHOLD_CSS_PX: f32 = 3.0;

#[derive(Default)]
pub(super) struct Selecting {
    press: Option<Press>,
    took_press: bool,
    anchor: Option<Anchor>,
    highlighted: Option<String>,
    recheck: bool,
    menu_press: bool,
}

struct Anchor {
    cell: TrackedGridRef,
    screen: ActiveScreen,
}

struct Press {
    link: Option<PrintedLink>,
    start_px: (f32, f32),
    pointer_px: (f32, f32),
    extends_by_cell: bool,
    dragged: bool,
}

impl Selecting {
    pub(super) fn copied(&self) -> &str {
        self.highlighted.as_deref().unwrap_or_default()
    }

    pub(super) fn recheck(&mut self) {
        self.recheck = true;
    }
}

impl GhosttyBackend {
    pub(super) fn highlight(&mut self, selection: Option<&Selection>) {
        if selection.is_none() && self.selecting.highlighted.is_none() {
            return;
        }
        let _ = self.mutate_terminal().set_selection(selection);
        self.selecting.highlighted = self.highlighted_text();
        self.selecting.recheck = false;
        self.emit(TerminalEngineEvent::Frame);
    }

    pub(super) fn end_highlight(&mut self) {
        self.highlight(None);
    }

    pub(super) fn end_replaced_highlight(&mut self) {
        if !self.selecting.recheck || self.hold_left().is_some_and(|left| !left.is_zero()) {
            return;
        }
        self.selecting.recheck = false;
        if self.selecting.highlighted.is_some()
            && self.highlighted_text() != self.selecting.highlighted
        {
            self.end_highlight();
        }
    }

    fn highlighted_text(&self) -> Option<String> {
        let terminal = self.view.terminal();
        let selection = terminal.selection().ok().flatten()?;
        let mut formatter = Formatter::new(terminal).ok()?;
        formatter.set_unwrap(true).ok()?;
        formatter.set_selection(Some(&selection)).ok()?;
        let bytes = formatter.format().ok()?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }

    pub(crate) fn reset_pointer(&mut self) -> Vec<TerminalEngineEvent> {
        self.let_go();
        self.drain_events()
    }

    fn let_go(&mut self) -> Option<Press> {
        if self.selecting.copied().trim().is_empty() {
            self.end_highlight();
        }
        self.selecting.press.take()
    }

    pub(super) fn select_with_pointer(
        &mut self,
        action: MouseAction,
        button: Option<MouseButton>,
        mods: Mods,
        at_px: (f32, f32),
        click_count: isize,
    ) -> bool {
        match (action, button) {
            (MouseAction::Press, Some(MouseButton::Left)) => {
                self.selecting.press = None;
                self.selecting.took_press = false;
                let link = self.link_at_px(mods, at_px);
                let shift = mods & ghostty_vt::GHOSTTY_MODS_SHIFT != 0;
                let option = mods & ghostty_vt::GHOSTTY_MODS_ALT != 0;
                if self.is_mouse_tracking() && link.is_none() && !shift && !option {
                    self.end_highlight();
                    return false;
                }
                self.press_at(link, shift, at_px, click_count);
                self.selecting.took_press = true;
                true
            }
            (MouseAction::Motion, Some(MouseButton::Left)) if self.selecting.press.is_some() => {
                self.drag_to(at_px);
                true
            }
            (MouseAction::Press, Some(MouseButton::Right)) => {
                self.selecting.menu_press = self.is_highlighted_at(at_px);
                self.selecting.menu_press
            }
            (MouseAction::Motion, Some(MouseButton::Right)) => self.selecting.menu_press,
            (MouseAction::Release, Some(MouseButton::Right)) => {
                std::mem::take(&mut self.selecting.menu_press)
            }
            (MouseAction::Motion, None) => {
                self.let_go();
                false
            }
            (MouseAction::Release, Some(MouseButton::Left)) => {
                let took_press = std::mem::take(&mut self.selecting.took_press);
                let Some(press) = self.let_go() else {
                    return took_press;
                };
                if !press.dragged
                    && let Some(link) = press.link
                    && self.link_at_px(mods, at_px).as_ref() == Some(&link)
                {
                    self.emit(TerminalEngineEvent::Link(link));
                }
                true
            }
            _ => false,
        }
    }

    fn is_highlighted_at(&self, (x_px, y_px): (f32, f32)) -> bool {
        self.cell_at_px(x_px, y_px)
            .is_some_and(|(col, row)| col < self.view.cols() && row < self.view.rows())
            && self
                .view
                .terminal()
                .is_selected(PointTag::Screen, self.nearest_cell((x_px, y_px)))
                .unwrap_or(false)
    }

    fn link_at_px(&self, mods: Mods, (x_px, y_px): (f32, f32)) -> Option<PrintedLink> {
        if mods & (ghostty_vt::GHOSTTY_MODS_CTRL | ghostty_vt::GHOSTTY_MODS_ALT) != 0 {
            return None;
        }
        let (col, row) = self.cell_at_px(x_px, y_px)?;
        self.link_hit_at(col, row).map(|hit| hit.printed)
    }

    fn press_at(
        &mut self,
        link: Option<PrintedLink>,
        shift: bool,
        at_px: (f32, f32),
        click_count: isize,
    ) {
        let extends = shift
            && click_count == 1
            && self.selecting.highlighted.is_some()
            && self.anchor_coord().is_some();
        self.selecting.press = Some(Press {
            link,
            start_px: at_px,
            pointer_px: at_px,
            extends_by_cell: click_count <= 1,
            dragged: extends || click_count > 1,
        });
        if extends {
            self.drag_to(at_px);
            return;
        }
        let coord = self.nearest_cell(at_px);
        let terminal = self.view.terminal();
        let selection = match click_count {
            ..=1 => None,
            2 => terminal
                .select_word_at(PointTag::Screen, coord)
                .ok()
                .flatten(),
            _ => terminal
                .select_line_at(PointTag::Screen, coord)
                .ok()
                .flatten(),
        };
        self.selecting.anchor = terminal
            .active_screen()
            .and_then(|screen| {
                let cell = terminal.tracked_grid_ref(PointTag::Screen, coord)?;
                Ok(Anchor { cell, screen })
            })
            .ok();
        self.highlight(selection.as_ref());
    }

    fn drag_to(&mut self, at_px: (f32, f32)) {
        let threshold = LINK_DRAG_THRESHOLD_CSS_PX * self.dpr.max(1.0);
        let Some(press) = self.selecting.press.as_mut() else {
            return;
        };
        press.pointer_px = at_px;
        press.dragged |= press.link.is_none()
            || (at_px.0 - press.start_px.0).hypot(at_px.1 - press.start_px.1) > threshold;
        if !press.extends_by_cell || !press.dragged {
            return;
        }
        let coord = self.nearest_cell(at_px);
        let Some(anchor) = self.anchor_coord() else {
            return;
        };
        if self.selecting.highlighted.is_none() && coord == anchor {
            return;
        }
        if let Ok(selection) = self.view.terminal().select_range(
            PointTag::Screen,
            anchor,
            PointTag::Screen,
            coord,
            false,
        ) {
            self.highlight(Some(&selection));
        }
    }

    fn anchor_coord(&self) -> Option<PointCoord> {
        let anchor = self.selecting.anchor.as_ref()?;
        (self.view.terminal().active_screen().ok()? == anchor.screen)
            .then(|| anchor.cell.point(PointTag::Screen))
            .flatten()
    }

    fn edge_passed(&self) -> Ordering {
        let Some(press) = self
            .selecting
            .press
            .as_ref()
            .filter(|p| p.extends_by_cell && p.dragged)
        else {
            return Ordering::Equal;
        };
        let top = self.padding_px[1] as f32;
        let height = self.view.rows() as f32 * self.geometry.cell_height.max(1) as f32;
        if press.pointer_px.1 < top {
            Ordering::Less
        } else if press.pointer_px.1 >= top + height {
            Ordering::Greater
        } else {
            Ordering::Equal
        }
    }

    pub(crate) fn drags_past_edge(&self) -> bool {
        self.edge_passed().is_ne()
    }

    pub(crate) fn scroll_past_edge(&mut self) -> bool {
        let before = self.view.viewport_y();
        let toward = self.edge_passed() as isize;
        let _ = self
            .view
            .terminal_mut()
            .scroll_viewport(ScrollViewport::Delta(toward));
        if self.view.viewport_y() == before {
            return false;
        }
        self.emit_scroll();
        if let Some(at_px) = self.selecting.press.as_ref().map(|press| press.pointer_px) {
            self.drag_to(at_px);
        }
        true
    }

    fn nearest_cell(&self, (x_px, y_px): (f32, f32)) -> PointCoord {
        let [left, top, ..] = self.padding_px;
        let (col, row) = self
            .cell_at_px(x_px.max(left as f32), y_px.max(top as f32))
            .unwrap_or_default();
        let col = col.min(self.view.cols().saturating_sub(1));
        let row = row.min(self.view.rows().saturating_sub(1));
        PointCoord {
            x: u16::try_from(col).unwrap_or(u16::MAX),
            y: u32::try_from(self.view.viewport_y().saturating_add(row)).unwrap_or(u32::MAX),
        }
    }
}
