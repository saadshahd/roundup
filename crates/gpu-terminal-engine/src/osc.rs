use gpu_terminal_host::daemon_replies::{Reply, TerminalQuery, decide};

#[must_use]
pub fn reply_query(reply: &[u8]) -> Option<TerminalQuery> {
    if let Some(rest) = reply.strip_prefix(b"\x1b]") {
        let text = std::str::from_utf8(rest).ok()?;
        let code = text.split(';').next()?.parse::<u16>().ok()?;
        return Some(TerminalQuery::Osc {
            code,
            data: "?".to_owned(),
        });
    }
    if reply.starts_with(b"\x1bP>|") {
        return Some(TerminalQuery::Csi {
            prefix: Some('>'),
            params: String::new(),
            final_byte: 'q',
        });
    }
    let body = reply.strip_prefix(b"\x1b[")?;
    if let Some(report) = body
        .strip_prefix(b"?")
        .and_then(|rest| rest.strip_suffix(b"$y"))
    {
        let mode = std::str::from_utf8(report)
            .ok()?
            .split(';')
            .next()?
            .parse()
            .ok()?;
        return Some(TerminalQuery::Mode { mode });
    }
    let (&last, params) = body.split_last()?;
    if last != b'c' {
        return None;
    }
    let prefix = match params.first() {
        Some(b'>') => Some('>'),
        Some(b'?') | None => None,
        Some(_) => return None,
    };
    Some(TerminalQuery::Csi {
        prefix,
        params: String::from_utf8_lossy(params.get(1..).unwrap_or(&[])).into_owned(),
        final_byte: 'c',
    })
}

#[must_use]
pub fn forwards_reply(reply: &[u8]) -> bool {
    match reply_query(reply) {
        Some(query) => decide(&query) == Reply::Forward,
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::forwards_reply;

    #[test]
    fn x21_the_engine_leaves_only_the_mode_2031_report_to_the_daemon() {
        assert!(!forwards_reply(b"\x1b[?2031;2$y"));
        assert!(forwards_reply(b"\x1b[?2026;2$y"));
    }
}
