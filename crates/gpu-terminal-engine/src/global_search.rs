//! Global scrollback search across every registered terminal session.
//!
//! Strategy: one full-buffer plain-text dump per terminal (a whole-buffer
//! `Selection` handed to `ghostty_vt::Formatter`, a single FFI pass covering the
//! active screen *and* every scrollback row), then substring matching in Rust.
//! `libghostty-vt`'s native `Search` engine remains the single-match selection
//! path (`GhosttyBackend::find`); this module is the many-hits listing path,
//! which the native engine cannot report in bulk.
//!
//! Row mapping: dump line `i` is absolute buffer row `i` (`0` = oldest
//! scrollback row, `scrollback_rows()` = first active-screen row). The formatter
//! drops only fully blank trailing rows, so the dump never exceeds the buffer.
//! Each line keeps one entry per physical row (no re-wrap), so `col` counts
//! characters from the row's left edge.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use ghostty_vt::{Format, Formatter, PointCoord, PointTag, Terminal};
use gpu_terminal_host::contract::TurnRow;
use serde::{Deserialize, Serialize};

use crate::manager::GpuTerminalManager;
use crate::session::GpuTerminalSession;

/// Options for [`GpuTerminalManager::search_all`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlobalSearchOptions {
    /// Needle text; empty searches still run and simply report zero hits.
    pub query: String,
    /// Compare bytes exactly instead of case-insensitively (ASCII folded).
    pub case_sensitive: bool,
    /// Keep at most this many hits per terminal; `0` means unlimited.
    pub max_per_terminal: usize,
    /// Keep at most this many hits overall; `0` means unlimited.
    pub max_total: usize,
    /// Restrict and order the search to these terminal ids; `None` searches
    /// every registered terminal in sorted id order.
    pub terminal_ids: Option<Vec<String>>,
}

/// One query match inside one terminal's buffer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlobalSearchHit {
    /// Terminal the match lives in.
    pub terminal_id: String,
    /// Absolute buffer row (`0` = oldest scrollback row).
    pub screen_row: usize,
    /// Character offset of the match start within [`GlobalSearchHit::line_text`]'s row.
    pub col: u16,
    /// Match length in characters.
    pub match_len: usize,
    /// The full row text, trailing whitespace trimmed.
    pub line_text: String,
    /// Position in the terminal's OSC 133 turn list (oldest first) when the
    /// match falls inside a tracked turn's row span.
    pub turn_index: Option<usize>,
    /// `true` when the row sits above the active screen (deep scrollback).
    pub is_scrollback: bool,
}

/// Result of [`GpuTerminalManager::search_all`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlobalSearchReport {
    /// The needle that was searched.
    pub query: String,
    /// Hits, newest first per terminal, terminals in requested or sorted order.
    pub hits: Vec<GlobalSearchHit>,
    /// Terminals actually scanned (known ids only).
    pub terminals_searched: usize,
    /// Whole-search wall time in microseconds.
    pub elapsed_us: u64,
    /// `true` when `max_per_terminal` or `max_total` cut matches off.
    pub truncated: bool,
}

impl GpuTerminalManager {
    /// Search the active screen and full scrollback of every registered session.
    ///
    /// Works identically for mounted and background (unmounted) sessions: it
    /// reads VT state only and never touches a `wgpu::Surface`.
    ///
    /// Sessions scan in parallel (one thread per session, bounded by the
    /// session count) since each session lives behind its own `Mutex` and the
    /// native formatter dump is the per-terminal hot path; results are merged
    /// in deterministic order.
    ///
    /// Ordering is deterministic: terminals in `opts.terminal_ids` order (or
    /// sorted ids), and within a terminal newest (highest row) first. Hits are
    /// bounded by `max_per_terminal` and `max_total` (`0` = unlimited) with
    /// `report.truncated` set when a bound cut matches off.
    pub fn search_all(&self, opts: &GlobalSearchOptions) -> GlobalSearchReport {
        let started = Instant::now();
        let order = self.search_order(opts.terminal_ids.as_deref());

        // Scan every requested terminal in parallel (one thread per session,
        // each behind its own `Mutex`); unknown ids drop out at lookup.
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

        // Merge in requested order, keeping only whole terminals' newest-first
        // matches until the global cap cuts the report off.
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

    /// Terminal ids to search, in deterministic order: the caller's list when
    /// given (unknown ids skipped during scan), otherwise every id sorted.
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

/// One terminal's scan output, produced on its own worker thread.
struct ScanResult {
    terminal_id: String,
    /// `false` when the id was unknown, the lock was poisoned, or the dump
    /// failed; the terminal is then skipped in the merge.
    searched: bool,
    scrollback_rows: usize,
    turns: Vec<TurnRow>,
    /// `(row, col, line)` matches, newest row first, already bounded by
    /// `max_per_terminal`.
    matches: Vec<(usize, usize, String)>,
    match_len: usize,
    /// `true` when `max_per_terminal` cut this terminal's matches off.
    capped: bool,
}

/// Scan one terminal's full buffer for `opts.query`, newest matches first.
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
    let Ok(session) = handle.lock() else {
        return empty;
    };
    let backend = session.backend();
    let terminal = backend.terminal();

    // The whole buffer arrives as one string; case-insensitive matching folds
    // it in place (ASCII fold preserves byte offsets and counts).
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
    // Newest (highest absolute row) first for most-recent-first results.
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

/// Dump every non-trailing-blank row of the terminal buffer as one `\n`-joined
/// string, newest-last, through a single native formatter pass. Line `i` in the
/// result is absolute buffer row `i`; the formatter drops only fully blank
/// trailing rows, so the dump never exceeds the buffer.
///
/// Returns `None` when the terminal reports no geometry or the formatter fails;
/// callers then skip the terminal instead of aborting the global search.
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
        // The formatter emits UTF-8; a lossy pass keeps search functional on
        // malformed cells instead of dropping the whole terminal.
        Err(e) => Some(String::from_utf8_lossy(e.as_bytes()).into_owned()),
    }
}

/// ASCII-only lowercase fold: byte-exact for every non-letter, so match
/// offsets in the folded text equal offsets in the original.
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

/// Index of the OSC 133 turn (oldest first) whose row span covers `row`.
fn turn_at(turns: &[gpu_terminal_host::contract::TurnRow], row: usize) -> Option<usize> {
    turns
        .iter()
        .position(|turn| turn.first <= row && row <= turn.last)
}
