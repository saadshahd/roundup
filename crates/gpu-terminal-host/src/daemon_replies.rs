//! U6146: which replies to a program's terminal queries the host claims, ported from
//! `daemonReplies.ts`. The Daemon already answers a program's colour query, DA1 and XTVERSION from
//! the App's scheme; a second reply would reach the program twice. Everything else — DA2, DSR, a
//! mode report such as `CSI ?996n` — the engine answers itself.

use serde::{Deserialize, Serialize};

/// One query a program sends, as the engine's parser raises it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TerminalQuery {
    /// An OSC `code` with its data; `?` asks, anything else sets.
    Osc { code: u16, data: String },
    /// A CSI sequence: its optional prefix (`>`, `<`, `?`), params and final byte.
    Csi {
        prefix: Option<char>,
        params: String,
        final_byte: char,
    },
}

/// What the host does with a query: `Suppress` claims it and sends nothing (the Daemon already
/// answered), `Forward` leaves it to the engine's own reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reply {
    Suppress,
    Forward,
}

/// U6146: the policy for one query.
///
/// Suppressed: `OSC 10 ?` and `OSC 11 ?` (the Daemon answers the colours from the scheme), `CSI c`
/// with no prefix (DA1) and `CSI >q` (XTVERSION, which herdr-core answers as Ghostty). A colour
/// *set* through `OSC 10`/`11` passes through, and `CSI >c` (DA2) is not DA1.
pub fn decide(query: &TerminalQuery) -> Reply {
    match query {
        TerminalQuery::Osc { code, data } => {
            if matches!(code, 10 | 11) && data == "?" {
                Reply::Suppress
            } else {
                Reply::Forward
            }
        }
        TerminalQuery::Csi {
            prefix, final_byte, ..
        } => match (prefix.as_ref(), final_byte) {
            (None, 'c') => Reply::Suppress,
            (Some('>'), 'q') => Reply::Suppress,
            _ => Reply::Forward,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn osc(code: u16, data: &str) -> TerminalQuery {
        TerminalQuery::Osc {
            code,
            data: data.to_owned(),
        }
    }

    fn csi(prefix: Option<char>, params: &str, final_byte: char) -> TerminalQuery {
        TerminalQuery::Csi {
            prefix,
            params: params.to_owned(),
            final_byte,
        }
    }

    #[test]
    fn u6146_the_daemon_s_answers_are_suppressed() {
        // The colour queries go to the Daemon's scheme answer.
        assert_eq!(decide(&osc(10, "?")), Reply::Suppress);
        assert_eq!(decide(&osc(11, "?")), Reply::Suppress);
        // DA1 and XTVERSION, with their exact prefix shapes.
        assert_eq!(decide(&csi(None, "", 'c')), Reply::Suppress);
        assert_eq!(decide(&csi(Some('>'), "0", 'q')), Reply::Suppress);
    }

    #[test]
    fn u6146_a_colour_set_and_every_other_query_passes_through() {
        // A colour set is not a query.
        assert_eq!(decide(&osc(10, "rgb:1/1/1")), Reply::Forward);
        assert_eq!(decide(&osc(11, "?x")), Reply::Forward);
        assert_eq!(decide(&osc(4, "?")), Reply::Forward);
        assert_eq!(decide(&osc(52, "?")), Reply::Forward);
        // DA2 is not DA1: its `>` prefix keeps it out of DA1's claim.
        assert_eq!(decide(&csi(Some('>'), "0", 'c')), Reply::Forward);
        assert_eq!(decide(&csi(Some('?'), "996", 'n')), Reply::Forward);
        assert_eq!(decide(&csi(None, "6", 'n')), Reply::Forward);
        assert_eq!(decide(&csi(None, "16", 't')), Reply::Forward);
        assert_eq!(decide(&csi(Some('>'), "4", 'q')), Reply::Suppress);
        assert_eq!(decide(&csi(Some('<'), "u", 'q')), Reply::Forward);
    }
}
