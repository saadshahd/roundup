const LOG_LINES: usize = 200;

fn named_cause(cause: &str) -> Option<String> {
    let cause = cause.split_whitespace().collect::<Vec<_>>().join(" ");
    if cause.is_empty() {
        return None;
    }
    let status = cause.strip_prefix("exit: ").and_then(|rest| {
        rest.strip_prefix("exit status")
            .or_else(|| rest.strip_prefix("signal"))
    });
    let alone = status.is_some_and(|rest| {
        rest.chars()
            .all(|c| c.is_ascii_digit() || ":()_ ".contains(c) || c.is_ascii_uppercase())
    });
    Some(if alone {
        "no cause: the call exited without output".to_owned()
    } else {
        cause
    })
}

fn counted(line: &str) -> (&str, usize) {
    line.rsplit_once(" x")
        .and_then(|(rest, n)| Some((rest, n.parse().ok()?)))
        .unwrap_or((line, 1))
}

pub(crate) fn log_failure(path: &std::path::Path, id: &str, name: &str, effect: &str, cause: &str) {
    let Some(cause) = named_cause(cause) else {
        return;
    };
    let now = time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default();
    let body = format!("agent {id} ({name}): {effect}: {cause}");
    let old = std::fs::read_to_string(path).unwrap_or_default();
    let mut lines: Vec<&str> = old.lines().collect();
    let mut count = 1;
    if let Some(last) = lines.last().copied() {
        let (rest, n) = counted(last);
        if rest.split_once(' ').is_some_and(|(_, tail)| tail == body) {
            count = n + 1;
            lines.pop();
        }
    }
    let line = if count > 1 {
        format!("{now} {body} x{count}")
    } else {
        format!("{now} {body}")
    };
    log::warn!("agents: {line}");
    let kept = lines.split_at(lines.len().saturating_sub(LOG_LINES - 1)).1;
    let mut text = kept.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    let _ = std::fs::write(path, format!("{text}{line}\n"));
}
