//! CA1, CA7: the Models and Efforts this Adapter offers: `config.toml`'s Model, then a built-in list.

use super::launch::codex_home;
use std::ffi::OsString;
use std::path::Path;

/// `(id, label)`: the Engine's own identity.
pub(crate) fn engine() -> (&'static str, &'static str) {
    ("codex", "Codex")
}

const BUILTIN: [(&str, &str); 2] = [("gpt-5-codex", "GPT-5 Codex"), ("gpt-5", "GPT-5")];

/// The values of Codex's `model_reasoning_effort` setting.
const EFFORTS: [(&str, &str); 4] = [
    ("minimal", "Minimal"),
    ("low", "Low"),
    ("medium", "Medium"),
    ("high", "High"),
];

pub(crate) fn models() -> Vec<(String, String)> {
    models_with(|name| std::env::var_os(name))
}

pub(super) fn models_with(var: impl Fn(&str) -> Option<OsString>) -> Vec<(String, String)> {
    let configured = codex_home(&var).and_then(|home| configured(&home.join("config.toml")));
    let builtin = BUILTIN
        .iter()
        .filter(|(id, _)| configured.as_deref() != Some(*id))
        .map(|&(id, label)| (id.to_owned(), label.to_owned()));
    let first = configured.as_ref().map(|id| (id.clone(), id.clone()));
    first.into_iter().chain(builtin).collect()
}

#[derive(serde::Deserialize)]
struct Config {
    model: Option<String>,
}

fn configured(file: &Path) -> Option<String> {
    let text = std::fs::read_to_string(file).ok()?;
    let config: Config = toml::from_str(&text).ok()?;
    config.model.filter(|id| !id.trim().is_empty())
}

pub(crate) fn efforts() -> &'static [(&'static str, &'static str)] {
    &EFFORTS
}

const COST_WEIGHT: f64 = 2.0;

pub(crate) fn quota_headroom() -> crate::auto_route::Reading {
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    quota_headroom_with(|name| std::env::var_os(name), now)
}

pub(super) fn quota_headroom_with(
    var: impl Fn(&str) -> Option<OsString>,
    now: i64,
) -> crate::auto_route::Reading {
    let windows: Vec<_> = codex_home(&var)
        .and_then(|home| newest_rate_limits(&home.join("sessions")))
        .unwrap_or_default()
        .into_iter()
        .map(|window| crate::auto_route::Window {
            used_pct: if window.resets_at < now {
                0.0
            } else {
                window.used_pct
            },
            ..window
        })
        .collect();
    crate::auto_route::Reading::from_windows(&windows, now, COST_WEIGHT)
}

fn newest(dir: &Path) -> Option<std::path::PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .max()
}

fn newest_rate_limits(sessions: &Path) -> Option<Vec<crate::auto_route::Window>> {
    let mut dir = sessions.to_path_buf();
    for _ in 0..3 {
        dir = newest(&dir)?;
    }
    let rollout = newest(&dir)?;
    let text = std::fs::read_to_string(rollout).ok()?;
    let limits = text.lines().rev().find_map(|line| {
        let value: serde_json::Value = serde_json::from_str(line).ok()?;
        value
            .pointer("/payload/rate_limits")
            .filter(|l| l.is_object())
            .cloned()
    })?;
    Some(
        ["primary", "secondary"]
            .iter()
            .filter_map(|key| {
                let window = limits.get(key)?;
                Some(crate::auto_route::Window {
                    used_pct: window.get("used_percent")?.as_f64()?,
                    resets_at: window.get("resets_at")?.as_i64()?,
                    window_secs: window.get("window_minutes")?.as_i64()? * 60,
                })
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ar2_codex_headroom_reads_the_newest_rollouts_rate_limits() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("sessions/2026/12/17");
        std::fs::create_dir_all(&dir).unwrap();
        let line = r#"{"payload":{"rate_limits":{"primary":{"used_percent":90.0,"window_minutes":300,"resets_at":10800},"secondary":{"used_percent":10.0,"window_minutes":10080,"resets_at":600000}}}}"#;
        std::fs::write(dir.join("rollout-a.jsonl"), format!("{{}}\n{line}\n")).unwrap();
        let var = |name: &str| (name == "CODEX_HOME").then(|| home.path().as_os_str().to_owned());
        let reading = quota_headroom_with(var, 0);
        assert!((reading.headroom.remaining_pct - 10.0).abs() < 1e-9);
        assert_eq!(reading.headroom.resets_at, 10800);
        assert!(reading.burn_ratio > 1.0);
        let none = quota_headroom_with(|_| None, 0);
        assert!((none.headroom.remaining_pct - 100.0).abs() < 1e-9);
    }

    fn headroom_at(now: i64) -> crate::auto_route::Reading {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("sessions/2026/12/17");
        std::fs::create_dir_all(&dir).unwrap();
        let line = r#"{"payload":{"rate_limits":{"primary":{"used_percent":90.0,"window_minutes":300,"resets_at":10800},"secondary":{"used_percent":10.0,"window_minutes":10080,"resets_at":600000}}}}"#;
        std::fs::write(dir.join("rollout-a.jsonl"), format!("{line}\n")).unwrap();
        let var = |name: &str| (name == "CODEX_HOME").then(|| home.path().as_os_str().to_owned());
        quota_headroom_with(var, now)
    }

    #[test]
    fn ar5_a_codex_window_that_has_reset_counts_as_zero_used() {
        let reading = headroom_at(600001);
        assert!((reading.headroom.remaining_pct - 100.0).abs() < 1e-9);
    }

    #[test]
    fn ar5_a_codex_window_not_yet_reset_keeps_its_used_percent() {
        let reading = headroom_at(10800);
        assert!((reading.headroom.remaining_pct - 10.0).abs() < 1e-9);
    }
}
