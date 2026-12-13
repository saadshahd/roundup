const ANCHOR_LINES: usize = 3;
const TAIL: usize = 16 << 10;
const KEEP: usize = 4 << 20;

#[derive(Default)]
pub(super) struct Seam {
    tail: Vec<u8>,
    pending: Option<Vec<u8>>,
    anchor: Vec<Vec<u8>>,
}

fn rows(bytes: &[u8]) -> Vec<(usize, &[u8])> {
    let mut end = 0;
    bytes
        .split_inclusive(|b| *b == b'\n')
        .filter(|row| row.ends_with(b"\n"))
        .map(|row| {
            end += row.len();
            let text = row.strip_suffix(b"\n").unwrap_or(row);
            (end, text.strip_suffix(b"\r").unwrap_or(text))
        })
        .collect()
}

impl Seam {
    pub(super) fn delivered(&mut self, bytes: &[u8]) {
        self.tail.extend_from_slice(bytes);
        if self.tail.len() > TAIL {
            let cut = self.tail.len() - TAIL;
            self.tail.drain(..cut);
        }
    }

    pub(super) fn reattached(&mut self) {
        let mut anchor: Vec<Vec<u8>> = rows(&self.tail)
            .into_iter()
            .map(|(_, text)| text)
            .filter(|text| !text.is_empty())
            .map(<[u8]>::to_vec)
            .collect();
        anchor.drain(..anchor.len().saturating_sub(ANCHOR_LINES));
        self.anchor = anchor;
        self.pending = Some(Vec::new());
    }

    pub(super) fn waiting(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn feed(&mut self, bytes: Vec<u8>) -> Vec<u8> {
        let Some(pending) = self.pending.as_mut() else {
            return bytes;
        };
        pending.extend_from_slice(&bytes);
        let size = pending.len();
        match self.after_anchor() {
            Some(rest) => {
                self.pending = None;
                rest
            }
            None if self.anchor.is_empty() || size > KEEP => self.give_up(),
            None => Vec::new(),
        }
    }

    pub(super) fn give_up(&mut self) -> Vec<u8> {
        let repaint = self.pending.take().unwrap_or_default();
        if self.anchor.is_empty() || repaint.is_empty() {
            return repaint;
        }
        let mut out = b"\r\n\x1b[2m[output while disconnected may be missing]\x1b[0m\r\n".to_vec();
        out.extend(repaint);
        out
    }

    fn after_anchor(&self) -> Option<Vec<u8>> {
        let pending = self.pending.as_ref()?;
        let k = self.anchor.len();
        if k == 0 {
            return None;
        }
        let rows = rows(pending);
        let at = rows.windows(k).rposition(|window| {
            window
                .iter()
                .zip(&self.anchor)
                .all(|((_, row), want)| row.ends_with(want))
        })?;
        let (end, _) = rows.get(at + k - 1)?;
        Some(pending.get(*end..)?.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbered(range: std::ops::RangeInclusive<u32>) -> Vec<u8> {
        range
            .flat_map(|n| format!("tick {n}\r\n").into_bytes())
            .collect()
    }

    #[test]
    fn mc14_gap_filled_from_history_without_duplicate_lines() {
        let mut seam = Seam::default();
        let seen = numbered(1..=10);
        seam.delivered(&seen);
        seam.reattached();
        let mut repaint = b"\x1b[!p".to_vec();
        repaint.extend(numbered(8..=20));
        let (head, tail) = repaint.split_at(repaint.len() / 2);
        let mut out = seam.feed(head.to_vec());
        out.extend(seam.feed(tail.to_vec()));
        out.extend(seam.feed(numbered(21..=22)));
        assert_eq!(out, numbered(11..=22));
        assert!(!seam.waiting());
    }

    #[test]
    fn mc14_a_repaint_without_the_seam_is_delivered_with_a_note() {
        let mut seam = Seam::default();
        seam.delivered(&numbered(1..=3));
        seam.reattached();
        assert!(seam.feed(numbered(90..=95)).is_empty());
        let out = String::from_utf8(seam.give_up()).unwrap();
        assert!(out.contains("may be missing"));
        assert!(out.contains("tick 90") && out.contains("tick 95"));
    }

    #[test]
    fn mc14_a_first_attach_holds_nothing_back() {
        let mut seam = Seam::default();
        seam.reattached();
        assert_eq!(seam.feed(b"first paint".to_vec()), b"first paint");
        assert!(!seam.waiting());
    }
}
