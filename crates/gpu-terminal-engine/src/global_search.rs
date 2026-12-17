use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use ghostty_vt::{Format, Formatter, PointCoord, PointTag, Terminal};
use gpu_terminal_host::contract::TurnRow;
use serde::{Deserialize, Serialize};

use crate::manager::GpuTerminalManager;
use crate::session::GpuTerminalSession;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlobalSearchOptions {
    pub query: String,
    pub case_sensitive: bool,
    pub max_per_terminal: usize,
    pub max_total: usize,
    pub terminal_ids: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlobalSearchHit {
    pub terminal_id: String,
    pub screen_row: usize,
    pub col: u16,
    pub match_len: usize,
    pub line_text: String,
    pub turn_index: Option<usize>,
    pub is_scrollback: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlobalSearchReport {
    pub query: String,
    pub hits: Vec<GlobalSearchHit>,
    pub terminals_searched: usize,
    pub elapsed_us: u64,
    pub truncated: bool,
}

impl GpuTerminalManager {
    pub fn search_all(&self, opts: &GlobalSearchOptions) -> GlobalSearchReport {
        let started = Instant::now();
        let order = self.search_order(opts.terminal_ids.as_deref());

        let handles: Vec<(String, Option<Arc<Mutex<GpuTerminalSession>>>)> = order
            .into_iter()
            .map(|id| {
                let handle = self.get(&id);
                (id, handle)
            })
            .collect();
        let results: Vec<ScanResult> = std::thread::scope(|scope| {
            handles
                .iter()
                .filter_map(|(id, handle)| handle.clone().map(|h| (id.clone(), h)))
                .map(|(id, handle)| scope.spawn(move || scan_terminal(id, Some(handle), opts)))
                .map(std::thread::ScopedJoinHandle::join)
                .filter_map(Result::ok)
                .collect()
        });
        let by_id: HashMap<&str, &ScanResult> = results
            .iter()
            .map(|r| (r.terminal_id.as_str(), r))
            .collect();

        let mut report = GlobalSearchReport {
            query: opts.query.clone(),
            hits: Vec::new(),
            terminals_searched: 0,
            elapsed_us: 0,
            truncated: false,
        };
        let total_cap = (opts.max_total != 0).then_some(opts.max_total);

        for (id, _) in &handles {
            if total_cap.is_some_and(|cap| report.hits.len() >= cap) {
                report.truncated = true;
                break;
            }
            let Some(result) = by_id.get(id.as_str()) else {
                continue;
            };
            if !result.searched {
                continue;
            }
            report.terminals_searched = report.terminals_searched.saturating_add(1);
            let match_len = result.match_len;
            for (row, col, line) in &result.matches {
                if total_cap.is_some_and(|cap| report.hits.len() >= cap) {
                    report.truncated = true;
                    break;
                }
                report.hits.push(GlobalSearchHit {
                    terminal_id: (*id).clone(),
                    screen_row: *row,
                    col: u16::try_from(*col).unwrap_or(u16::MAX),
                    match_len,
                    line_text: line.clone(),
                    turn_index: turn_at(&result.turns, *row),
                    is_scrollback: *row < result.scrollback_rows,
                });
            }
            if result.capped {
                report.truncated = true;
            }
        }

        report.elapsed_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
        report
    }

    fn search_order(&self, terminal_ids: Option<&[String]>) -> Vec<String> {
        match terminal_ids {
            Some(ids) => ids.to_vec(),
            None => {
                let mut ids = self.ids();
                ids.sort();
                ids
            }
        }
    }
}

struct ScanResult {
    terminal_id: String,
    searched: bool,
    scrollback_rows: usize,
    turns: Vec<TurnRow>,
    matches: Vec<(usize, usize, String)>,
    match_len: usize,
    capped: bool,
}

fn scan_terminal(
    terminal_id: String,
    handle: Option<Arc<Mutex<GpuTerminalSession>>>,
    opts: &GlobalSearchOptions,
) -> ScanResult {
    let empty = ScanResult {
        terminal_id,
        searched: false,
        scrollback_rows: 0,
        turns: Vec::new(),
        matches: Vec::new(),
        match_len: 0,
        capped: false,
    };
    let Some(handle) = handle else {
        return empty;
    };
    if opts.query.is_empty() {
        return ScanResult {
            searched: true,
            ..empty
        };
    }
    let Ok(session) = handle.lock() else {
        return empty;
    };
    let backend = session.backend();
    let terminal = backend.terminal();

    let Some(text) = dump_buffer_text(terminal) else {
        return empty;
    };
    let hay: Cow<'_, str> = if opts.case_sensitive {
        Cow::Owned(text)
    } else {
        let mut folded = text.into_bytes();
        folded.make_ascii_lowercase();
        match String::from_utf8(folded) {
            Ok(folded) => Cow::Owned(folded),
            Err(_) => return empty,
        }
    };
    let needle: Cow<'_, str> = if opts.case_sensitive {
        Cow::Borrowed(&opts.query)
    } else {
        Cow::Owned(fold_ascii(&opts.query))
    };
    let match_len = needle.chars().count();
    let scrollback_rows = terminal.scrollback_rows().unwrap_or(0);
    let turns = backend.turns();

    let per_terminal_cap = (opts.max_per_terminal != 0).then_some(opts.max_per_terminal);
    let mut matches: Vec<(usize, usize, String)> = Vec::new();
    let mut capped = false;
    let lines: Vec<&str> = hay.split('\n').collect();
    for (row, line) in lines.into_iter().enumerate().rev() {
        if per_terminal_cap.is_some_and(|cap| matches.len() >= cap) {
            capped = true;
            break;
        }
        let Some(byte) = line.find(needle.as_ref()) else {
            continue;
        };
        let col = line.get(..byte).map_or(0, |prefix| prefix.chars().count());
        matches.push((row, col, line.to_owned()));
    }

    ScanResult {
        terminal_id: empty.terminal_id,
        searched: true,
        scrollback_rows,
        turns,
        matches,
        match_len,
        capped,
    }
}

fn dump_buffer_text(terminal: &Terminal) -> Option<String> {
    let cols = terminal.cols().ok()?;
    let total = terminal.total_rows().ok()?;
    if total == 0 || cols == 0 {
        return Some(String::new());
    }

    let last_row = u32::try_from(total - 1).ok()?;
    let selection = terminal
        .select_range(
            PointTag::Screen,
            PointCoord { x: 0, y: 0 },
            PointTag::Screen,
            PointCoord {
                x: cols - 1,
                y: last_row,
            },
            false,
        )
        .ok()?;

    let mut formatter = Formatter::new(terminal).ok()?;
    formatter.set_format(Format::Plain).ok()?;
    formatter.set_selection(Some(&selection)).ok()?;
    formatter.set_trim(true).ok()?;
    let bytes = formatter.format().ok()?;

    match String::from_utf8(bytes) {
        Ok(text) => Some(text),
        Err(e) => Some(String::from_utf8_lossy(e.as_bytes()).into_owned()),
    }
}

fn fold_ascii(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if ch.is_ascii_alphabetic() {
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

fn turn_at(turns: &[gpu_terminal_host::contract::TurnRow], row: usize) -> Option<usize> {
    turns
        .iter()
        .position(|turn| turn.first <= row && row <= turn.last)
}
