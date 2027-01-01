use crate::auto_route::{Reading, Window};
use crate::limits::{Groups, never, run};
use std::time::Duration;

const COST_WEIGHT: f64 = 3.0;
pub(crate) const GEMINI: &str = "Gemini Models";
pub(crate) const MARK_MS: i64 = 5 * 60 * 60 * 1000;
pub(crate) const CLAUDE_AND_GPT: &str = "Claude and GPT models";

pub(crate) fn read_limits(now: i64, bound: Duration) -> Result<Groups, String> {
    let bin = super::launch::BIN.chosen();
    let output = run(&bin, &["usage", "--json"], "", never, bound)?;
    parse_usage(&output, now)
}

pub(crate) fn group_of(model: &str) -> &'static str {
    if model.to_ascii_lowercase().contains("gemini") {
        GEMINI
    } else {
        CLAUDE_AND_GPT
    }
}

fn window_secs(window: &str) -> Option<i64> {
    match window {
        "weekly" => Some(7 * 24 * 60 * 60),
        "5h" => Some(5 * 60 * 60),
        other => {
            log::warn!("agy usage: unknown window label {other:?}");
            None
        }
    }
}

pub(crate) fn mark_end(until: i64, mark_ms: i64, reading: &Reading, now: i64) -> i64 {
    let stopped_at = until - mark_ms / 1000;
    if reading.read_at.is_none_or(|at| at < stopped_at) {
        return until;
    }
    reading
        .windows
        .iter()
        .map(|w| w.normalized(now))
        .filter(|n| n.is_short && n.remaining_frac <= crate::auto_route::SHORT_FLOOR)
        .map(|n| n.resets_at)
        .max()
        .unwrap_or(until)
}

fn reset_time(value: &serde_json::Value) -> Option<i64> {
    match value {
        serde_json::Value::String(text) => {
            time::OffsetDateTime::parse(text, &time::format_description::well_known::Rfc3339)
                .ok()
                .map(time::OffsetDateTime::unix_timestamp)
        }
        other => other.as_i64(),
    }
}

pub(crate) fn parse_usage(output: &str, now: i64) -> Result<Groups, String> {
    let value: serde_json::Value = serde_json::from_str(output).map_err(|err| err.to_string())?;
    let groups = value
        .pointer("/command/data/groups")
        .and_then(serde_json::Value::as_array)
        .ok_or("no groups")?;
    let read: Groups = groups
        .iter()
        .filter_map(|group| {
            let name = ["name", "group", "title"]
                .iter()
                .find_map(|key| group.get(key)?.as_str())?;
            let windows: Vec<Window> = group
                .get("buckets")?
                .as_array()?
                .iter()
                .filter_map(|bucket| {
                    let remaining = bucket.get("remaining_fraction")?.as_f64()?;
                    let resets_at = reset_time(bucket.get("reset_time")?)?;
                    Some(Window {
                        used_pct: (1.0 - remaining) * 100.0,
                        resets_at,
                        window_secs: window_secs(bucket.get("window")?.as_str()?)?,
                    })
                })
                .collect();
            (!windows.is_empty()).then(|| {
                (
                    name.to_owned(),
                    Reading::from_windows(&windows, now, COST_WEIGHT),
                )
            })
        })
        .collect();
    if read.is_empty() {
        return Err("no bucket".to_owned());
    }
    Ok(read)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECORDED: &str = r#"{"command":{"data":{"groups":[
      {"name":"Gemini Models","buckets":[
        {"window":"weekly","remaining_fraction":0.8,"reset_time":"1970-01-08T00:00:00Z"},
        {"window":"5h","remaining_fraction":0.25,"reset_time":"1970-01-01T05:00:00Z"}]},
      {"name":"Claude and GPT models","buckets":[
        {"window":"weekly","remaining_fraction":0.6,"reset_time":"1970-01-08T00:00:00Z"}]}]}}}"#;

    fn group(name: &str) -> Reading {
        parse_usage(RECORDED, 0)
            .unwrap()
            .into_iter()
            .find(|(own, _)| own == name)
            .unwrap()
            .1
    }

    #[test]
    fn ar6_antigravity_reads_the_tightest_window_of_the_models_group() {
        let gemini = group(GEMINI);
        assert!((gemini.headroom.remaining_pct - 80.0).abs() < 1e-9);
        assert_eq!(gemini.headroom.resets_at, 604_800);
        assert_eq!(gemini.burst(0), Some((25.0, 18_000)));
    }

    #[test]
    fn ar7_an_antigravity_model_reads_only_its_own_group() {
        assert_eq!(group_of("gemini-4-neon-high"), GEMINI);
        assert_eq!(group_of("claude-sonnet-5"), CLAUDE_AND_GPT);
        assert_eq!(group_of("gpt-oss-120b"), CLAUDE_AND_GPT);
        assert!((group(CLAUDE_AND_GPT).headroom.remaining_pct - 60.0).abs() < 1e-9);
    }

    #[test]
    fn ar7_the_tightest_window_of_a_group_decides() {
        let weekly_only = RECORDED.replace("0.25", "0.95");
        let gemini = parse_usage(&weekly_only, 0).unwrap();
        assert!((gemini[0].1.headroom.remaining_pct - 80.0).abs() < 1e-9);
        assert!((gemini[0].1.burst(0).unwrap().0 - 95.0).abs() < 1e-9);
    }

    #[test]
    fn ar5_an_antigravity_window_past_reset_counts_as_zero_used() {
        let read = parse_usage(RECORDED, 18_001).unwrap();
        let gemini = &read.iter().find(|(own, _)| own == GEMINI).unwrap().1;
        assert!((gemini.headroom.remaining_pct - 80.0).abs() < 1e-9);
        assert!((gemini.burst(18_001).unwrap().0 - 100.0).abs() < 1e-9);
        let reset_all = parse_usage(RECORDED, 604_801).unwrap();
        let gemini = &reset_all.iter().find(|(own, _)| own == GEMINI).unwrap().1;
        assert!((gemini.headroom.remaining_pct - 100.0).abs() < 1e-9);
        assert!((gemini.surplus(604_801).unwrap() - 0.0).abs() < 1e-9);
    }

    #[test]
    fn ar10_a_malformed_output_reads_as_no_reading() {
        assert!(parse_usage("{}", 0).is_err());
    }

    fn spent_short(now: i64, read_at: i64) -> Reading {
        let window = Window {
            used_pct: 100.0,
            resets_at: now + 13_000,
            window_secs: 18_000,
        };
        Reading::from_windows(&[window], now, COST_WEIGHT).read_at(read_at)
    }

    #[test]
    fn ar16_mark_end_infers_the_stop_time_from_the_hook_mark_length() {
        let payload = serde_json::json!({
            "hookEventName": "Stop",
            "terminationReason": "ERROR",
            "error": "RESOURCE_EXHAUSTED (code 429)",
        });
        let until_ms = crate::agy::quota_exhausted(&payload, 1_000_000).unwrap();
        let until = until_ms / 1000;
        let reset = 2_000 + 13_000;
        assert_eq!(
            mark_end(until, MARK_MS, &spent_short(2_000, 1_001), 2_000),
            reset
        );
        assert_eq!(
            mark_end(until, MARK_MS, &spent_short(2_000, 999), 2_000),
            until
        );
    }

    #[test]
    fn ar16_a_mark_of_another_length_ends_at_the_reset_once_read() {
        let mark_ms = 2 * 60 * 60 * 1000;
        let until = 1_000 + 2 * 60 * 60;
        assert_eq!(
            mark_end(until, mark_ms, &spent_short(2_000, 1_001), 2_000),
            15_000
        );
        assert_eq!(
            mark_end(until, mark_ms, &spent_short(2_000, 999), 2_000),
            until
        );
    }
}
