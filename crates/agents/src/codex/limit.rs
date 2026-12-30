use crate::auto_route::{Reading, Window};
use crate::limits::{Groups, run};
use std::time::Duration;

const COST_WEIGHT: f64 = 2.0;
const REQUESTS: &str = concat!(
    r#"{"id":1,"method":"initialize","params":{"clientInfo":{"name":"roundup","version":"0"}}}"#,
    "\n",
    r#"{"method":"initialized"}"#,
    "\n",
    r#"{"id":2,"method":"account/rateLimits/read"}"#,
    "\n",
);

pub(crate) fn read_limits(now: i64, bound: Duration) -> Result<Groups, String> {
    let bin = super::launch::BIN.chosen();
    let output = run(&bin, &["app-server"], REQUESTS, answered, bound)?;
    parse_rate_limits(&output, now).map(|reading| vec![(String::new(), reading)])
}

fn answer(line: &str) -> Option<serde_json::Value> {
    let value: serde_json::Value = serde_json::from_str(line).ok()?;
    (value.get("id")? == 2).then_some(value)
}

fn answered(output: &str) -> bool {
    output.lines().any(|line| answer(line).is_some())
}

pub(super) fn parse_rate_limits(output: &str, now: i64) -> Result<Reading, String> {
    let reply = output
        .lines()
        .find_map(answer)
        .ok_or("no rate limits reply")?;
    let limits = reply
        .pointer("/result/rateLimits")
        .or_else(|| reply.get("result"))
        .ok_or("no rate limits")?;
    let windows: Vec<Window> = ["primary", "secondary"]
        .iter()
        .filter_map(|key| {
            let window = limits.get(key).filter(|window| window.is_object())?;
            let resets_at = window.get("resetsAt")?.as_i64()?;
            let used = window.get("usedPercent")?.as_f64()?;
            Some(Window {
                used_pct: used,
                resets_at,
                window_secs: window.get("windowDurationMins")?.as_i64()? * 60,
            })
        })
        .collect();
    if windows.is_empty() {
        return Err("no window".to_owned());
    }
    Ok(Reading::from_windows(&windows, now, COST_WEIGHT))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECORDED: &str = concat!(
        r#"{"id":1,"result":{"userAgent":"codex"}}"#,
        "\n",
        r#"{"id":2,"result":{"rateLimits":{"primary":{"usedPercent":9,"windowDurationMins":43200,"resetsAt":600000},"secondary":{"usedPercent":90,"windowDurationMins":300,"resetsAt":10800}}}}"#,
        "\n",
    );

    #[test]
    fn ar6_codex_reads_primary_and_secondary_windows_from_rate_limits_read() {
        let reading = parse_rate_limits(RECORDED, 0).unwrap();
        assert!((reading.headroom.remaining_pct - 91.0).abs() < 1e-9);
        assert_eq!(reading.headroom.resets_at, 600_000);
        assert_eq!(reading.burst(0), Some((10.0, 10_800)));
        assert!(answered(RECORDED));
        assert!(!answered(r#"{"id":1,"result":{}}"#));
    }

    #[test]
    fn ar5_a_codex_window_that_has_reset_counts_as_zero_used() {
        let reading = parse_rate_limits(RECORDED, 600_001).unwrap();
        assert!((reading.headroom.remaining_pct - 100.0).abs() < 1e-9);
        assert!((reading.surplus(600_001).unwrap() - 0.0).abs() < 1e-9);
        assert!((reading.burst(600_001).unwrap().0 - 100.0).abs() < 1e-9);
    }

    #[test]
    fn ar5_a_codex_window_not_yet_reset_keeps_its_used_percent() {
        let reading = parse_rate_limits(RECORDED, 10_800).unwrap();
        assert!((reading.headroom.remaining_pct - 91.0).abs() < 1e-9);
        assert!((reading.burst(10_800).unwrap().0 - 100.0).abs() < 1e-9);
        let before = parse_rate_limits(RECORDED, 10_799).unwrap();
        assert!((before.burst(10_799).unwrap().0 - 10.0).abs() < 1e-9);
    }

    #[test]
    fn ar10_a_malformed_output_reads_as_no_reading() {
        assert!(parse_rate_limits("garbage", 0).is_err());
        assert!(parse_rate_limits(r#"{"id":2,"result":{}}"#, 0).is_err());
    }
}
