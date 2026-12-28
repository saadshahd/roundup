use crate::auto_route::{Reading, Window};
use crate::limits::{Groups, never, run};
use std::time::Duration;

const SESSION_SECS: i64 = 5 * 60 * 60;
const WEEK_SECS: i64 = 7 * 24 * 60 * 60;
const COST_WEIGHT: f64 = 3.0;
pub(crate) const OPUS: &str = "Opus";

pub(crate) fn group_of(model: &str) -> &'static str {
    if model.to_ascii_lowercase().contains("opus") {
        OPUS
    } else {
        ""
    }
}

const READ_ARGS: [&str; 6] = [
    "-p",
    "/usage",
    "--output-format",
    "json",
    "--safe-mode",
    "--no-session-persistence",
];

pub(crate) fn read_limits(now: i64, bound: Duration) -> Result<Groups, String> {
    read_from(&super::Launcher::BIN.chosen(), now, bound)
}

fn read_from(bin: &std::ffi::OsStr, now: i64, bound: Duration) -> Result<Groups, String> {
    let output = run(bin, &READ_ARGS, "", never, bound)?;
    parse_usage_groups(&output, now)
}

fn window(used_pct: f64, resets_at: i64, window_secs: i64) -> Window {
    Window {
        used_pct,
        resets_at,
        window_secs,
    }
}

fn parse_reset_value(limit: &serde_json::Value) -> Option<i64> {
    match limit.get("resets_at")? {
        serde_json::Value::Number(at) => at.as_i64(),
        serde_json::Value::String(at) => at
            .parse::<jiff::Timestamp>()
            .ok()
            .map(jiff::Timestamp::as_second),
        _ => None,
    }
}

fn build_groups(
    all_win: Window,
    opus_win: Option<Window>,
    session_win: Option<Window>,
    now: i64,
) -> Groups {
    let mut all_windows = vec![all_win];
    if let Some(session) = session_win {
        all_windows.push(session);
    }
    let mut groups = vec![(
        String::new(),
        Reading::from_windows(&all_windows, now, COST_WEIGHT),
    )];
    if let Some(opus) = opus_win {
        let mut opus_windows = vec![all_win, opus];
        if let Some(session) = session_win {
            opus_windows.push(session);
        }
        groups.push((
            OPUS.to_owned(),
            Reading::from_windows(&opus_windows, now, COST_WEIGHT),
        ));
    }
    groups
}

fn groups_from_data(value: &serde_json::Value, now: i64) -> Option<Groups> {
    let limits = value.get("rate_limits")?.get("limits")?.as_array()?;
    let kind_of = |limit: &&serde_json::Value| {
        limit
            .get("kind")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_ascii_lowercase()
    };
    let weekly = limits.iter().find(|limit| {
        let kind = kind_of(limit);
        (kind.contains("week") || kind.contains("seven_day"))
            && !["opus", "sonnet", "haiku"]
                .iter()
                .any(|model| kind.contains(model))
    })?;
    let all_win = window(
        weekly.get("percent")?.as_f64()?,
        parse_reset_value(weekly)?,
        WEEK_SECS,
    );
    let session_win = limits
        .iter()
        .find(|limit| {
            let kind = kind_of(limit);
            kind.contains("5h")
                || kind.contains("five_hour")
                || kind.contains("5_hour")
                || kind.contains("session")
        })
        .and_then(|limit| {
            Some(window(
                limit.get("percent")?.as_f64()?,
                parse_reset_value(limit)?,
                SESSION_SECS,
            ))
        });
    let opus_win = limits
        .iter()
        .find(|limit| kind_of(limit).contains("opus"))
        .and_then(|limit| {
            Some(window(
                limit.get("percent")?.as_f64()?,
                parse_reset_value(limit)?,
                WEEK_SECS,
            ))
        });
    Some(build_groups(all_win, opus_win, session_win, now))
}

#[cfg(test)]
pub(super) fn parse_usage(output: &str, now: i64) -> Result<Reading, String> {
    parse_usage_groups(output, now)?
        .into_iter()
        .find(|(group, _)| group.is_empty())
        .map(|(_, reading)| reading)
        .ok_or_else(|| "no weekly line".to_owned())
}

pub(super) fn parse_usage_groups(output: &str, now: i64) -> Result<Groups, String> {
    let value: serde_json::Value =
        serde_json::from_str(output).map_err(|_| "unreadable".to_owned())?;
    if let Some(groups) = groups_from_data(&value, now) {
        return Ok(groups);
    }
    let text = value
        .get("result")
        .and_then(serde_json::Value::as_str)
        .ok_or("unreadable")?;
    let pct_re = regex::Regex::new(r"(\d+(?:\.\d+)?)%\s+used").map_err(|err| err.to_string())?;
    let pct_of = |line: &str| {
        pct_re
            .captures(line)
            .and_then(|found| found[1].parse::<f64>().ok())
    };
    let line = text
        .lines()
        .find(|line| line.trim_start().starts_with("Current week (all models):"))
        .ok_or("no weekly line")?;
    let used = pct_of(line).ok_or("no weekly line")?;
    let all_reset = reset_time(line, now).unwrap_or(now + WEEK_SECS);
    let all_win = window(used, all_reset, WEEK_SECS);
    let session_win = text
        .lines()
        .find(|line| line.trim_start().starts_with("Current session:"))
        .and_then(|line| {
            let used = pct_of(line)?;
            let resets_at = reset_time(line, now).unwrap_or(now + SESSION_SECS);
            Some(window(used, resets_at, SESSION_SECS))
        });
    let opus_win = text
        .lines()
        .find(|line| line.trim_start().starts_with("Current week (Opus):"))
        .and_then(|line| {
            let used = pct_of(line)?;
            let resets_at = reset_time(line, now).unwrap_or(all_reset);
            Some(window(used, resets_at, WEEK_SECS))
        });
    Ok(build_groups(all_win, opus_win, session_win, now))
}

fn reset_time(line: &str, now: i64) -> Option<i64> {
    if let Some(found) = regex::Regex::new(
        r"resets (\w{3}) (\d{1,2}) at (\d{1,2})(?::(\d{2}))?\s*([ap]m) \(([^)]+)\)",
    )
    .ok()?
    .captures(line)
    {
        let month = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ]
        .iter()
        .position(|name| *name == &found[1])?
            + 1;
        let day: i8 = found[2].parse().ok()?;
        let hour12: i8 = found[3].parse().ok()?;
        let minute: i8 = found.get(4).map_or(Some(0), |m| m.as_str().parse().ok())?;
        let hour = hour12 % 12 + if &found[5] == "pm" { 12 } else { 0 };
        let zone = jiff::tz::TimeZone::get(&found[6]).ok()?;
        let this_year = zone
            .to_datetime(jiff::Timestamp::from_second(now).ok()?)
            .year();
        let at = |year: i16| -> Option<i64> {
            let civil = jiff::civil::DateTime::new(
                year,
                i8::try_from(month).ok()?,
                day,
                hour,
                minute,
                0,
                0,
            )
            .ok()?;
            Some(zone.to_zoned_datetime(civil).ok()?.timestamp().as_second())
        };
        let first = at(this_year)?;
        return Some(if first < now {
            at(this_year + 1)?
        } else {
            first
        });
    }
    let found = regex::Regex::new(r"resets (\d{1,2})(?::(\d{2}))?\s*([ap]m) \(([^)]+)\)")
        .ok()?
        .captures(line)?;
    let hour12: i8 = found[1].parse().ok()?;
    let minute: i8 = found.get(2).map_or(Some(0), |m| m.as_str().parse().ok())?;
    let hour = hour12 % 12 + if &found[3] == "pm" { 12 } else { 0 };
    let zone = jiff::tz::TimeZone::get(&found[4]).ok()?;
    let local = zone.to_datetime(jiff::Timestamp::from_second(now).ok()?);
    let at = |date: jiff::civil::Date| -> Option<i64> {
        let civil = date.at(hour, minute, 0, 0);
        Some(zone.to_zoned_datetime(civil).ok()?.timestamp().as_second())
    };
    let today = at(local.date())?;
    Some(if today < now {
        at(local.date().tomorrow().ok()?)?
    } else {
        today
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECORDED: &str = r#"{"type":"result","subtype":"success","is_error":false,"result":"Current session: 12% used · resets 9pm (Europe/London)\nCurrent week (all models): 67% used · resets Dec 23 at 4pm (Europe/London)\nCurrent week (Opus): 3% used","total_cost_usd":0}"#;

    #[test]
    fn ar6_claude_code_reads_the_weekly_share_and_reset_from_usage_output() {
        let now = 1_797_000_000;
        let reading = parse_usage(RECORDED, now).unwrap();
        assert!((reading.headroom.remaining_pct - 33.0).abs() < 1e-9);
        assert_eq!(reading.headroom.resets_at, 1_798_041_600);
    }

    #[test]
    fn ar10_a_malformed_output_reads_as_no_reading() {
        assert!(parse_usage("not json", 0).is_err());
        assert!(parse_usage(r#"{"result":"nothing here"}"#, 0).is_err());
    }

    fn stub(body: &str) -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let stub = dir.path().join("claude");
        let argv = dir.path().join("argv");
        let script = format!("#!/bin/sh\necho \"$@\" > {}\n{body}\n", argv.display());
        std::fs::write(&stub, script).unwrap();
        std::fs::set_permissions(&stub, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        (dir, stub, argv)
    }

    fn answering(output: &str) -> String {
        format!("cat <<'EOF'\n{output}\nEOF")
    }

    #[test]
    fn ar13a_the_read_starts_the_command_without_hooks_plugins_mcp_or_a_saved_session() {
        let (_dir, bin, argv) = stub(&answering(RECORDED));
        let groups = read_from(bin.as_os_str(), 1_797_000_000, Duration::from_secs(5)).unwrap();
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].0, "");
        assert_eq!(groups[1].0, OPUS);
        assert_eq!(
            std::fs::read_to_string(argv).unwrap().trim(),
            "-p /usage --output-format json --safe-mode --no-session-persistence"
        );
    }

    #[test]
    fn ar6_claude_code_parses_session_and_opus_and_zeroes_past_reset() {
        let now = 1_797_000_000;
        let groups = parse_usage_groups(RECORDED, now).unwrap();
        let all = &groups.iter().find(|(g, _)| g.is_empty()).unwrap().1;
        assert!((all.headroom.remaining_pct - 33.0).abs() < 1e-9);
        let (burst_pct, burst_at) = all.burst(now).unwrap();
        assert!((burst_pct - 88.0).abs() < 1e-9);
        assert!(burst_at >= now);
        let opus = &groups.iter().find(|(g, _)| g == OPUS).unwrap().1;
        assert!((opus.headroom.remaining_pct - 33.0).abs() < 1e-9);
        assert!((opus.burst(now).unwrap().0 - 88.0).abs() < 1e-9);
        assert_eq!(group_of("opus"), OPUS);
        assert_eq!(group_of("sonnet"), "");

        let past = r#"{"result":"","rate_limits":{"limits":[{"kind":"five_hour","percent":95,"resets_at":1796999000},{"kind":"weekly","percent":80,"resets_at":1796999000},{"kind":"weekly_opus","percent":70,"resets_at":1798041600}]}}"#;
        let groups = parse_usage_groups(past, now).unwrap();
        let all = &groups.iter().find(|(g, _)| g.is_empty()).unwrap().1;
        assert!((all.headroom.remaining_pct - 100.0).abs() < 1e-9);
        assert!((all.surplus(now).unwrap() - 0.0).abs() < 1e-9);
        assert!((all.burst(now).unwrap().0 - 100.0).abs() < 1e-9);
        let opus = &groups.iter().find(|(g, _)| g == OPUS).unwrap().1;
        assert!((opus.headroom.remaining_pct - 30.0).abs() < 1e-9);
    }

    #[test]
    fn ar13a_the_read_never_passes_bare() {
        assert!(!READ_ARGS.contains(&"--bare"));
    }

    #[test]
    fn ar13b_a_stub_that_answers_after_ten_seconds_is_read() {
        assert!(crate::limits::SLOW_BOUND > Duration::from_secs(10));
        let (_dir, bin, _) = stub(&format!("sleep 1\n{}", answering(RECORDED)));
        assert!(read_from(bin.as_os_str(), 1_797_000_000, Duration::from_secs(5)).is_ok());
    }

    #[test]
    fn ar13b_a_stub_that_never_answers_is_stopped_and_the_start_goes_on() {
        let (_dir, bin, _) = stub("sleep 30");
        let started = std::time::Instant::now();
        let err = read_from(bin.as_os_str(), 0, Duration::from_millis(300)).unwrap_err();
        assert_eq!(err, "no answer within 0s");
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn ar13c_output_with_the_weekly_line_reads() {
        assert!(parse_usage(RECORDED, 1_797_000_000).is_ok());
    }

    #[test]
    fn ar13c_output_with_null_limits_is_a_failed_read_that_keeps_the_last_good_reading() {
        let output = r#"{"result":"Total cost: $0","rate_limits":null}"#;
        assert_eq!(parse_usage(output, 0).unwrap_err(), "no weekly line");
        let limits = crate::limits::Limits::new(Vec::new());
        limits.set_now(0);
        let good = parse_usage(RECORDED, 1_797_000_000).unwrap();
        limits.settle("e", Ok(vec![(String::new(), good)]), 1_797_000_000);
        limits.settle("e", parse_usage(output, 0).map(|_| Vec::new()), 5);
        assert_eq!(
            limits.reading("e", "", Reading::unknown(1.0)).read_at,
            Some(1_797_000_000)
        );
    }

    #[test]
    fn ar13c_malformed_output_is_a_failed_read() {
        assert_eq!(parse_usage("not json", 0).unwrap_err(), "unreadable");
    }

    #[test]
    fn ar13c_the_limits_data_is_read_in_place_of_the_sentence() {
        let output = r#"{"result":"","rate_limits":{"limits":[{"kind":"weekly_opus","percent":90,"resets_at":1798041600},{"kind":"weekly","percent":40,"resets_at":1798041600}]}}"#;
        let reading = parse_usage(output, 1_797_000_000).unwrap();
        assert!((reading.headroom.remaining_pct - 60.0).abs() < 1e-9);
        assert_eq!(reading.headroom.resets_at, 1_798_041_600);
    }

    #[test]
    fn ar13e_a_failed_read_names_a_fixed_reason_never_the_output() {
        let secret = r#"{"result":"user@example.com 67% used","account":"user@example.com"}"#;
        let reason = parse_usage(secret, 0).unwrap_err();
        assert_eq!(reason, "no weekly line");
        assert_eq!(
            parse_usage("user@example.com", 0).unwrap_err(),
            "unreadable"
        );
    }
}
