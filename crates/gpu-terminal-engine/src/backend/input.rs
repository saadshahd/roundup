use ghostty_vt::{
    Key, KeyAction, KeyEvent, Mods, MouseAction, MouseButton, MouseEvent, OptionAsAlt, Paste,
    PasteSource,
};
use gpu_terminal_host::mac_keys::{self, KeyEvent as MacKeyEvent};

use super::GhosttyBackend;
use crate::EngineError;
use crate::events::TerminalEngineEvent;

impl GhosttyBackend {
    pub fn handle_key_event(
        &mut self,
        action: KeyAction,
        key: Key,
        mods: Mods,
        text: Option<&str>,
        unshifted_codepoint: Option<u32>,
    ) -> Result<Vec<TerminalEngineEvent>, EngineError> {
        self.key_encoder.set_from_terminal(&self.terminal)?;
        self.key_encoder.macos_option_as_alt(OptionAsAlt::True)?;
        let mut ev = KeyEvent::new()?;
        ev.action(action).key(key).mods(mods);
        if let Some(cp) = unshifted_codepoint {
            ev.unshifted_codepoint(cp);
        }
        if let Some(t) = text {
            ev.text(t);
        }
        let encoded = self.key_encoder.encode(&ev)?;
        if !encoded.is_empty() {
            self.push_event(TerminalEngineEvent::Input {
                bytes: encoded,
                user_input: true,
            });
        }
        Ok(self.drain_events())
    }

    pub fn send_user_input(&mut self, bytes: Vec<u8>) -> Vec<TerminalEngineEvent> {
        if !bytes.is_empty() {
            self.push_event(TerminalEngineEvent::Input {
                bytes,
                user_input: true,
            });
        }
        self.drain_events()
    }

    pub fn handle_mac_key(&mut self, event: MacKeyEvent) -> Vec<TerminalEngineEvent> {
        if let Some(bytes) = mac_keys::key_bytes(event) {
            self.push_event(TerminalEngineEvent::Input {
                bytes: bytes.as_bytes().to_vec(),
                user_input: true,
            });
        }
        self.drain_events()
    }

    pub fn handle_mouse_event(
        &mut self,
        action: MouseAction,
        button: Option<MouseButton>,
        mods: Mods,
        x_px: f32,
        y_px: f32,
    ) -> Result<Vec<TerminalEngineEvent>, EngineError> {
        let tracking = self.terminal.mouse_tracking().unwrap_or(false);
        if tracking {
            self.mouse_encoder.set_from_terminal(&self.terminal)?;
            self.mouse_encoder.size_with_padding(
                self.surface_width_px,
                self.surface_height_px,
                self.cell_width_px,
                self.cell_height_px,
                self.padding_top_px,
                self.padding_bottom_px,
                self.padding_right_px,
                self.padding_left_px,
            )?;
            let any_pressed = match action {
                MouseAction::Press => {
                    button.is_some()
                        && !matches!(button, Some(MouseButton::Four | MouseButton::Five))
                }
                MouseAction::Motion => button.is_some(),
                MouseAction::Release => false,
            };
            self.mouse_encoder.any_button_pressed(any_pressed)?;
            let mut ev = MouseEvent::new()?;
            ev.action(action).mods(mods).position(x_px, y_px);
            if let Some(btn) = button {
                ev.button(btn);
            } else {
                ev.no_button();
            }
            let encoded = self.mouse_encoder.encode(&ev)?;
            if !encoded.is_empty() {
                self.push_event(TerminalEngineEvent::Input {
                    bytes: encoded,
                    user_input: true,
                });
            }
            return Ok(self.drain_events());
        }

        let term_x = x_px - (self.padding_left_px as f32);
        let term_y = y_px - (self.padding_top_px as f32);
        if action == MouseAction::Press
            && button == Some(MouseButton::Left)
            && term_x >= 0.0
            && term_y >= 0.0
        {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let col = (term_x / (self.cell_width_px.max(1) as f32)).floor() as usize;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let row = (term_y / (self.cell_height_px.max(1) as f32)).floor() as usize;
            if let Some(printed) = self.link_at(col, row) {
                self.push_event(TerminalEngineEvent::Link(printed));
            }
        }

        Ok(self.drain_events())
    }

    pub fn paste(&mut self, text: &str) -> Result<Vec<TerminalEngineEvent>, EngineError> {
        if text.is_empty() {
            return Ok(Vec::new());
        }
        if let Ok(mut guard) = self.effects_bus.lock() {
            guard.in_paste = true;
        }
        let mut paste = Paste::text(text.as_bytes().to_vec());
        paste.source = PasteSource::Clipboard;
        paste.allow_unsafe = true;
        let res = self.terminal.paste(&paste);
        if let Ok(mut guard) = self.effects_bus.lock() {
            guard.in_paste = false;
        }
        let _ = res?;
        self.drain_effects();
        Ok(self.drain_events())
    }
}
