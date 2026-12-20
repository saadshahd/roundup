use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TerminalQuery {
    Osc {
        code: u16,
        data: String,
    },
    Csi {
        prefix: Option<char>,
        params: String,
        final_byte: char,
    },
    Mode {
        mode: u16,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reply {
    Suppress,
    Forward,
}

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
        TerminalQuery::Mode { mode: 2031 } => Reply::Suppress,
        TerminalQuery::Mode { .. } => Reply::Forward,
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
        assert_eq!(decide(&osc(10, "?")), Reply::Suppress);
        assert_eq!(decide(&osc(11, "?")), Reply::Suppress);
        assert_eq!(decide(&csi(None, "", 'c')), Reply::Suppress);
        assert_eq!(decide(&csi(Some('>'), "0", 'q')), Reply::Suppress);
    }

    #[test]
    fn u6146_a_colour_set_and_every_other_query_passes_through() {
        assert_eq!(decide(&osc(10, "rgb:1/1/1")), Reply::Forward);
        assert_eq!(decide(&osc(11, "?x")), Reply::Forward);
        assert_eq!(decide(&osc(4, "?")), Reply::Forward);
        assert_eq!(decide(&osc(52, "?")), Reply::Forward);
        assert_eq!(decide(&csi(Some('>'), "0", 'c')), Reply::Forward);
        assert_eq!(decide(&csi(Some('?'), "996", 'n')), Reply::Forward);
        assert_eq!(decide(&csi(None, "6", 'n')), Reply::Forward);
        assert_eq!(decide(&csi(None, "16", 't')), Reply::Forward);
        assert_eq!(decide(&csi(Some('>'), "4", 'q')), Reply::Suppress);
        assert_eq!(decide(&csi(Some('<'), "u", 'q')), Reply::Forward);
    }
}
