//! R28 (`scenarios/perf.md`): the narrow per-metric check a perf climb scores.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::process::Command;

/// Every committed budget names a metric a run can sample, so `--metric` can score any of them;
/// the App-observed metrics (R8) are supplied by a file, never by `one_run`.
#[test]
fn r28_every_budgeted_metric_has_a_narrow_workload() {
    let budgets: BTreeMap<String, serde_json::Value> = serde_json::from_slice(include_bytes!(
        "../../perf/budgets.json"
    ))
    .unwrap();

    let unnamed: Vec<&String> = budgets
        .keys()
        .filter(|name| {
            !perf::measure::known_metric(name) && !perf::felt::APP_OBSERVED.contains(&name.as_str())
        })
        .collect();

    assert_eq!(unnamed, Vec::<&String>::new(), "metric no workload samples");

    let mut seen = perf::measure::METRICS.to_vec();
    seen.sort_unstable();
    let count = seen.len();
    seen.dedup();
    assert_eq!(seen.len(), count, "METRICS repeats a name");
}

/// The narrow gate judges only its own metric: another budget's absence is no refusal, and the
/// selected metric's absence still is.
#[test]
fn r28_a_narrowed_gate_judges_only_its_metric() {
    use perf::budget::{Budget, Budgets, Report, judge_all};

    fn budgets(names: &[&str]) -> Budgets {
        names
            .iter()
            .map(|name| {
                (
                    (*name).to_string(),
                    Budget {
                        limit: Some(10.0),
                        noise: 0.0,
                        baseline: BTreeMap::new(),
                        max_load_per_cpu: BTreeMap::new(),
                    },
                )
            })
            .collect()
    }

    fn report(metrics: &[(&str, f64)]) -> Report {
        Report {
            os: "macos".into(),
            class: None,
            cpus: 16,
            runs: 1,
            loads: vec![0.1],
            metrics: metrics
                .iter()
                .map(|(name, value)| ((*name).to_string(), *value))
                .collect(),
            per_run: BTreeMap::new(),
            skipped: Vec::new(),
        }
    }

    let both = budgets(&["cold_start_ms", "rss_extra_mb"]);
    let narrowed = {
        let mut single = Budgets::new();
        single.insert("cold_start_ms".to_string(), both["cold_start_ms"].clone());
        single
    };

    // Both metrics measured, one over limit: the narrowed gate misses only its own.
    let outcome = judge_all(&report(&[("cold_start_ms", 11.0), ("rss_extra_mb", 1.0)]), &narrowed)
        .unwrap();
    assert_eq!(
        outcome.misses.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(),
        vec!["cold_start_ms"]
    );

    // The selected metric never sampled: still the missing-measurement refusal.
    assert!(judge_all(&report(&[("rss_extra_mb", 1.0)]), &narrowed).is_err());
}

/// A typo in `--metric` exits 2 before the Daemon ever starts.
#[test]
fn r28_an_unknown_metric_exits_2_before_any_daemon() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let daemon = dir.path().join("rupd");
    std::fs::write(&daemon, "#!/bin/sh\ntouch marker\n").unwrap();
    std::fs::set_permissions(&daemon, std::fs::Permissions::from_mode(0o700)).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_perf"))
        .args([
            "--budgets",
            concat!(env!("CARGO_MANIFEST_DIR"), "/budgets.json"),
            "--metric",
            "coldstart_ms",
            "--runs",
            "1",
        ])
        .arg("--rupd")
        .arg(&daemon)
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(2));
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(error.contains("coldstart_ms"), "{error}");
    assert!(error.contains("cold_start_ms"), "{error}");
    assert!(!dir.path().join("marker").exists(), "the Daemon started");
}
