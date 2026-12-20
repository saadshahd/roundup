use crate::auto_route::{Reading, Window};
use crate::limits::{Groups, never, run};
use std::time::Duration;

const WEEK_SECS: i64 = 7 * 24 * 60 * 60;
const COST_WEIGHT: f64 = 3.0;

pub(crate) fn read_limits(now: i64, bound: Duration) -> Result<Groups, String> {
    let bin = std::env::var_os("ROUNDUP_CLAUDE_BIN")
        .filter(|bin| !bin.is_empty())
        .unwrap_or_else(|| "claude".into());
    let output = run(
        &bin,
        &["-p", "/usage", "--output-format", "json"],
        "",
        never,
        bound,
    )?;
    parse_usage(&output, now).map(|reading| vec![(String::new(), reading)])
}

pub(super) fn parse_usage(output: &str, now: i64) -> Result<Reading, String> {
    let value: serde_json::Value = serde_json::from_str(output).map_err(|err| err.to_string())?;
    let text = value
        .get("result")
        .and_then(serde_json::Value::as_str)
        .ok_or("no result text")?;
    let line = text
        .lines()
        .find(|line| line.trim_start().starts_with("Current week (all models):"))
        .ok_or("no weekly line")?;
    let used = regex::Regex::new(r"(\d+(?:\.\d+)?)%\s+used")
        .map_err(|err| err.to_string())?
        .captures(line)
        .and_then(|found| found[1].parse::<f64>().ok())
        .ok_or("no share used")?;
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

    #[test]
    fn ar6_a_read_runs_no_prompt_and_reports_no_cost() {
        let dir = tempfile::tempdir().unwrap();
        let stub = dir.path().join("claude");
        let argv = dir.path().join("argv");
        let script = format!(
            "#!/bin/sh\necho \"$@\" > {}\ncat <<'EOF'\n{RECORDED}\nEOF\n",
            argv.display()
        );
        std::fs::write(&stub, script).unwrap();
        std::fs::set_permissions(&stub, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        let output = run(
            stub.as_os_str(),
            &["-p", "/usage", "--output-format", "json"],
            "",
            never,
            Duration::from_secs(5),
        )
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(argv).unwrap().trim(),
            "-p /usage --output-format json"
        );
        let value: serde_json::Value = serde_json::from_str(&output).unwrap();
        assert_eq!(value["total_cost_usd"], 0);
    }
}
