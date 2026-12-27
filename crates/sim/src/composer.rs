//! The line in which a pretend agent program takes what is typed to it.

use futures::StreamExt;
use futures::channel::mpsc;

pub const CTRL_C: u8 = b'\x03';
const PASTE: &[u8] = b"\x1b[200~";
const PASTED: &[u8] = b"\x1b[201~";

pub enum Key {
    /// Enter on this text, which has left the line.
    Enter(String),
    Escape,
    /// Whether it threw away text that stood in the line.
    CtrlC {
        draft: bool,
    },
}

pub struct Composer {
    keys: mpsc::UnboundedReceiver<Vec<u8>>,
    pending: Vec<u8>,
}

impl Composer {
    pub fn new(keys: mpsc::UnboundedReceiver<Vec<u8>>) -> Self {
        Self {
            keys,
            pending: Vec::new(),
        }
    }

    /// The next key that does something; waits for ever when the Terminal is gone.
    pub async fn key(&mut self) -> Key {
        loop {
            if let Some(end) = self.end() {
                let line: Vec<u8> = self.pending.drain(..=end).collect();
                let text = String::from_utf8_lossy(&line[..end])
                    .replace("\x1b[200~", "")
                    .replace("\x1b[201~", "");
                return if line[end] == CTRL_C {
                    Key::CtrlC {
                        draft: !text.is_empty(),
                    }
                } else {
                    Key::Enter(text)
                };
            }
            match self.keys.next().await {
                Some(more) if more == b"\x1b" => return Key::Escape,
                Some(more) => self.pending.extend(more),
                None => futures::future::pending().await,
            }
        }
    }

    /// Where the first key stands that ends the line; inside a bracketed paste there is none.
    fn end(&self) -> Option<usize> {
        let mut inside = false;
        let mut at = 0;
        loop {
            let rest = &self.pending[at..];
            match rest.first()? {
                0x1b if rest.starts_with(PASTE) => (inside, at) = (true, at + PASTE.len()),
                0x1b if rest.starts_with(PASTED) => (inside, at) = (false, at + PASTED.len()),
                &(b'\r' | CTRL_C) if !inside => return Some(at),
                _ => at += 1,
            }
        }
    }
}
