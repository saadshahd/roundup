//! OSC and PTY-reply parsing helpers: escape-sequence classification for the
//! VT write path, OSC 7501 fallback parsing, OSC 7503 shorthand
//! normalization, and percent decoding.

use gpu_terminal_host::daemon_replies::{self, Reply, TerminalQuery};

use crate::events::ProgramStatusEvent;

pub(crate) fn contains_osc_introducer(bytes: &[u8]) -> bool {
    let mut prev_esc = false;
    for &b in bytes {
        if b == 0x9d || (prev_esc && b == b']') {
            return true;
        }
        prev_esc = b == 0x1b;
    }
    false
}

/// Filter `libghostty-vt` `write_pty` replies through `gpu_terminal_host::daemon_replies`
/// so roundup never double-replies to DA1, XTVERSION, or OSC 10/11 queries.
pub(crate) fn should_forward_pty_reply(bytes: &[u8]) -> bool {
    let Some(query) = classify_pty_reply(bytes) else {
        return true;
    };
    daemon_replies::decide(&query) == Reply::Forward
}

fn classify_pty_reply(bytes: &[u8]) -> Option<TerminalQuery> {
    // DA1 reply: `ESC [ ? <params> c`
    if bytes.starts_with(b"\x1b[?") && bytes.last() == Some(&b'c') {
        return Some(TerminalQuery::Csi {
            prefix: None,
            params: String::new(),
            final_byte: 'c',
        });
    }
    // XTVERSION reply: `ESC P > | ... ST`
    if bytes.starts_with(b"\x1bP>|") {
        return Some(TerminalQuery::Csi {
            prefix: Some('>'),
            params: "0".to_owned(),
            final_byte: 'q',
        });
    }
    // OSC 10 foreground color query reply: `ESC ] 10 ; ...`
    if bytes.starts_with(b"\x1b]10;") {
        return Some(TerminalQuery::Osc {
            code: 10,
            data: "?".to_owned(),
        });
    }
    // OSC 11 background color query reply: `ESC ] 11 ; ...`
    if bytes.starts_with(b"\x1b]11;") {
        return Some(TerminalQuery::Osc {
            code: 11,
            data: "?".to_owned(),
        });
    }
    None
}

pub(crate) fn normalize_shorthand_osc_7503(parts: &[&str]) -> Vec<String> {
    let mut out = Vec::with_capacity(parts.len().saturating_add(1));
    let mut has_path = false;
    let mut has_action = false;
    let mut alt_val: Option<&str> = None;

    for &part in parts {
        let Some((key, val)) = part.split_once('=') else {
            continue;
        };
        match key {
            "id" => out.push(format!("i={val}")),
            "cols" => out.push(format!("c={val}")),
            "rows" => out.push(format!("r={val}")),
            "path" => {
                has_path = true;
                out.push(format!("path={val}"));
            }
            "alt" => {
                alt_val = Some(val);
            }
            "a" => {
                has_action = true;
                out.push(format!("a={val}"));
            }
            _ => out.push(part.to_owned()),
        }
    }
    if !has_path && let Some(alt) = alt_val {
        out.push(format!("path={alt}"));
    }
    if !has_action {
        out.push("U=1".to_owned());
    }
    out
}

pub(crate) fn extract_fallback_osc_7501(slice: &[u8]) -> Option<ProgramStatusEvent> {
    // Locate the trailing `ESC ] 7501;` (or 8-bit `0x9d 7501;`) in `slice`.
    let marker = b"7501;";
    let pos = slice
        .windows(marker.len())
        .rposition(|w| w == marker)?;
    let has_osc_intro = (pos >= 2 && slice.get(pos - 2..pos) == Some(b"\x1b]"))
        || (pos >= 1 && slice.get(pos - 1) == Some(&0x9d));
    if !has_osc_intro {
        return None;
    }
    let body_bytes = slice.get(pos + marker.len()..)?;
    let trimmed = if body_bytes.ends_with(b"\x1b\\") {
        body_bytes.get(..body_bytes.len().saturating_sub(2))?
    } else if body_bytes.ends_with(b"\x07") || body_bytes.ends_with(&[0x9c]) {
        body_bytes.get(..body_bytes.len().saturating_sub(1))?
    } else {
        body_bytes
    };
    parse_osc_7501_fallback(&String::from_utf8_lossy(trimmed))
}

pub(crate) fn parse_osc_7501_fallback(body: &str) -> Option<ProgramStatusEvent> {
    let mut state = String::new();
    let mut kind = "none".to_owned();
    let mut progress = None;
    let mut id = String::new();
    let mut app = String::new();
    let mut title = String::new();
    let mut message = String::new();

    for token in body.split([';', ':']) {
        let Some((k, v)) = token.split_once('=') else {
            continue;
        };
        match k {
            "state" => state = v.to_owned(),
            "kind" => kind = v.to_owned(),
            "progress" => progress = v.parse::<u8>().ok(),
            "id" => id = v.to_owned(),
            "app" => app = v.to_owned(),
            "title" | "label" => title = decode_percent_basic(v),
            "msg" | "message" => message = decode_percent_basic(v),
            _ => {}
        }
    }
    if state.is_empty() {
        return None;
    }
    Some(ProgramStatusEvent {
        state,
        kind,
        progress,
        id,
        app,
        title,
        message,
    })
}

fn decode_percent_basic(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes.get(i) == Some(&b'%')
            && let (Some(&hi), Some(&lo)) = (bytes.get(i + 1), bytes.get(i + 2))
            && let (Some(h), Some(l)) = (hex_nibble(hi), hex_nibble(lo))
        {
            out.push((h << 4) | l);
            i += 3;
            continue;
        }
        if let Some(&b) = bytes.get(i) {
            out.push(b);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
