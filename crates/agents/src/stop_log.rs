use std::path::Path;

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

pub(crate) fn log_failure(path: &Path, id: &str, name: &str, effect: &str, cause: &str) {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn log_of(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap_or_default()
    }

    #[test]
    fn sn_the_log_keeps_its_last_200_lines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stop-check.log");
        for n in 0..250 {
            log_failure(&path, "a1", "n", "stays", &format!("cause {n}"));
        }
        let text = log_of(&path);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 200);
        assert!(lines[0].contains("cause 50"));
        assert!(lines[199].contains("cause 249"));
    }

    #[test]
    fn sn2_the_same_cause_five_times_is_one_line_x5() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stop-check.log");
        let log = |id: &str, cause: &str| log_failure(&path, id, "n", "stays", cause);
        for _ in 0..5 {
            log("a1", "boom");
        }
        let text = log_of(&path);
        assert_eq!(text.lines().count(), 1, "{text}");
        assert!(text.trim_end().ends_with("boom x5"), "{text}");
        log("a1", "other");
        log("a2", "other");
        log("a1", "other");
        assert_eq!(log_of(&path).lines().count(), 4);
    }

    #[test]
    fn sn3_an_empty_cause_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stop-check.log");
        log_failure(&path, "a1", "n", "stays", " \n");
        assert_eq!(log_of(&path), "");
    }

    #[test]
    fn sn3_an_exit_status_alone_is_never_the_line() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stop-check.log");
        for cause in ["exit: exit status: 1", "exit: exit status 1"] {
            log_failure(&path, "a1", "n", "stays", cause);
        }
        let text = log_of(&path);
        assert!(
            text.contains("no cause: the call exited without output"),
            "{text}"
        );
        assert!(!text.contains("exit status"), "{text}");
    }
}
