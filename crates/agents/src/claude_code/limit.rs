use crate::auto_route::{Reading, Window};
use crate::limits::{Groups, never, run};
use std::time::Duration;

const WEEK_SECS: i64 = 7 * 24 * 60 * 60;
const COST_WEIGHT: f64 = 3.0;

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
    parse_usage(&output, now).map(|reading| vec![(String::new(), reading)])
}

fn weekly_from_data(value: &serde_json::Value, now: i64) -> Option<Reading> {
    let limits = value.get("rate_limits")?.get("limits")?.as_array()?;
    let weekly = limits.iter().find(|limit| {
        let kind = limit
            .get("kind")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_ascii_lowercase();
        (kind.contains("week") || kind.contains("seven_day"))
            && !["opus", "sonnet", "haiku"]
                .iter()
                .any(|model| kind.contains(model))
    })?;
    let used = weekly.get("percent")?.as_f64()?;
    let resets_at = match weekly.get("resets_at")? {
        serde_json::Value::Number(at) => at.as_i64()?,
        serde_json::Value::String(at) => at.parse::<jiff::Timestamp>().ok()?.as_second(),
        _ => return None,
    };
    let window = Window {
        used_pct: used,
        resets_at,
        window_secs: WEEK_SECS,
    };
    Some(Reading::from_windows(&[window], now, COST_WEIGHT))
}

pub(super) fn parse_usage(output: &str, now: i64) -> Result<Reading, String> {
    let value: serde_json::Value =
        serde_json::from_str(output).map_err(|_| "unreadable".to_owned())?;
    if let Some(reading) = weekly_from_data(&value, now) {
        return Ok(reading);
    }
    let text = value
        .get("result")
        .and_then(serde_json::Value::as_str)
        .ok_or("unreadable")?;
    let line = text
        .lines()
        .find(|line| line.trim_start().starts_with("Current week (all models):"))
        .ok_or("no weekly line")?;
    let used = regex::Regex::new(r"(\d+(?:\.\d+)?)%\s+used")
        .map_err(|err| err.to_string())?
        .captures(line)
        .and_then(|found| found[1].parse::<f64>().ok())
        .ok_or("no weekly line")?;
    let resets_at = reset_time(line, now).unwrap_or(now + WEEK_SECS);
    let window = Window {
        used_pct: used,
        resets_at,
        window_secs: WEEK_SECS,
    };
    Ok(Reading::from_windows(&[window], now, COST_WEIGHT))
}

fn reset_time(line: &str, now: i64) -> Option<i64> {
    let found = regex::Regex::new(
        r"resets (\w{3}) (\d{1,2}) at (\d{1,2})(?::(\d{2}))?\s*([ap]m) \(([^)]+)\)",
    )
    .ok()?
    .captures(line)?;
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
        let civil =
            jiff::civil::DateTime::new(year, i8::try_from(month).ok()?, day, hour, minute, 0, 0)
                .ok()?;
        Some(zone.to_zoned_datetime(civil).ok()?.timestamp().as_second())
    };
    let first = at(this_year)?;
    Some(if first < now {
        at(this_year + 1)?
    } else {
        first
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
        assert_eq!(groups.len(), 1);
        assert_eq!(
            std::fs::read_to_string(argv).unwrap().trim(),
            "-p /usage --output-format json --safe-mode --no-session-persistence"
        );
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
