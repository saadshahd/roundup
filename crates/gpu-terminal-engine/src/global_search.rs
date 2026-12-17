use crate::{EngineError, GpuTerminalManager};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub terminal_id: String,
    pub line: usize,
    pub start: usize,
    pub end: usize,
    pub text: String,
}

fn fold(text: &str) -> Vec<char> {
    text.chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect()
}

fn line_hits(line: &str, needle: &[char]) -> Vec<(usize, usize)> {
    if needle.is_empty() {
        return Vec::new();
    }
    let folded = fold(line);
    let mut out = Vec::new();
    let mut next = 0;
    for (at, window) in folded.windows(needle.len()).enumerate() {
        if at >= next && window == needle {
            out.push((at, at + needle.len()));
            next = at + needle.len();
        }
    }
    out
}

pub fn search_text(terminal_id: &str, text: &str, query: &str) -> Vec<SearchHit> {
    let needle = fold(query);
    let mut hits = Vec::new();
    for (line, row) in text.lines().enumerate() {
        for (start, end) in line_hits(row, &needle) {
            hits.push(SearchHit {
                terminal_id: terminal_id.to_owned(),
                line,
                start,
                end,
                text: row.to_owned(),
            });
        }
    }
    hits
}

pub fn global_search(
    manager: &GpuTerminalManager,
    terminal_ids: &[&str],
    query: &str,
) -> Result<Vec<SearchHit>, EngineError> {
    let mut hits = Vec::new();
    for id in terminal_ids {
        let text = manager.with_session(id, |session| session.plain_text())?;
        hits.extend(search_text(id, &text, query));
    }
    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{GhosttyBackend, Size, TerminalBackend};

    fn backend() -> GhosttyBackend {
        let size = Size { cols: 40, rows: 6 };
        let color = crate::Rgba {
            r: 20,
            g: 20,
            b: 20,
            a: 255,
        };
        let theme = crate::ThemePalette {
            fg: color,
            bg: color,
            cursor: color,
            selection_bg: color,
            selection_fg: None,
            ansi: [color; 16],
        };
        GhosttyBackend::new(size, theme).expect("backend")
    }

    #[test]
    fn t15_search_reads_screen_text_not_escape_bytes() {
        let mut backend = backend();
        backend.write("Nee\x1b[1mdle \x1b[31mred\x1b[0m İ needle\r\nm 1\r\n".as_bytes());
        let text = backend.plain_text();
        let found: Vec<_> = search_text("a", &text, "NEEDLE")
            .iter()
            .map(|h| (h.line, h.start, h.end))
            .collect();
        assert_eq!(found, [(0, 0, 6), (0, 13, 19)]);
        assert!(search_text("a", &text, "\x1b").is_empty());
        assert!(search_text("a", &text, "").is_empty());
        assert_eq!(search_text("a", &text, "1").len(), 1);
    }

    #[test]
    fn t15_search_spans_backends_with_char_ranges() {
        let (mut a, mut b) = (backend(), backend());
        a.write("héllo Needle\r\nnone\r\n".as_bytes());
        b.write(b"x needle needle\r\n");
        let mut hits = search_text("a", &a.plain_text(), "NEEDLE");
        hits.extend(search_text("b", &b.plain_text(), "NEEDLE"));
        let found: Vec<_> = hits
            .iter()
            .map(|h| (h.terminal_id.as_str(), h.line, h.start, h.end))
            .collect();
        assert_eq!(found, [("a", 0, 6, 12), ("b", 0, 2, 8), ("b", 0, 9, 15)]);
    }
}
