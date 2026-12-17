use crate::{EngineError, GpuTerminalManager};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub terminal_id: String,
    pub line: usize,
    pub start: usize,
    pub end: usize,
    pub text: String,
}

fn line_hits(line: &str, needle: &[char]) -> Vec<(usize, usize)> {
    let folded: Vec<char> = line.chars().flat_map(char::to_lowercase).collect();
    if needle.is_empty() || folded.len() != line.chars().count() {
        return Vec::new();
    }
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

pub fn global_search(
    manager: &GpuTerminalManager,
    terminal_ids: &[&str],
    query: &str,
) -> Result<Vec<SearchHit>, EngineError> {
    let needle: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    let mut hits = Vec::new();
    for id in terminal_ids {
        let data = manager.with_session(id, |session| session.serialize().data)?;
        for (line, text) in data.lines().enumerate() {
            for (start, end) in line_hits(text, &needle) {
                hits.push(SearchHit {
                    terminal_id: (*id).to_owned(),
                    line,
                    start,
                    end,
                    text: text.to_owned(),
                });
            }
        }
    }
    Ok(hits)
}
