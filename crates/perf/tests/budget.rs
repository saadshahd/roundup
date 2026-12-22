#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;

use perf::budget::{Budget, Budgets, Miss, Outcome, Report, judge, judge_all, median};

fn budget(limit: Option<f64>, noise: f64, baseline: &[(&str, f64)]) -> Budget {
    Budget {
        limit,
        noise,
        baseline: baseline
            .iter()
            .map(|(os, value)| (os.to_string(), *value))
            .collect(),
        max_load_per_cpu: BTreeMap::new(),
    }
}

fn report(os: &str, metrics: &[(&str, f64)]) -> Report {
    Report {
        os: os.into(),
        class: None,
        cpus: 1,
        runs: 1,
        loads: vec![0.0],
        metrics: metrics
            .iter()
            .map(|(name, value)| (name.to_string(), *value))
            .collect(),
        per_run: BTreeMap::new(),
        skipped: Vec::new(),
    }
}

#[test]
fn r1_a_value_nine_percent_over_its_baseline_passes_and_ten_percent_is_the_edge() {
    let b = budget(None, 0.0, &[("linux", 100.0)]);

    assert_eq!(judge(109.0, &b, "linux"), None);
    assert_eq!(judge(110.0, &b, "linux"), None);
}

#[test]
fn r2_a_value_eleven_percent_over_its_baseline_fails() {
    let b = budget(None, 0.0, &[("linux", 100.0)]);

    assert!(
        matches!(judge(111.0, &b, "linux"), Some(Miss::Regressed { baseline, .. }) if baseline == 100.0)
    );
}

#[test]
fn r3_a_value_over_the_limit_fails_whatever_the_baseline() {
    let b = budget(Some(300.0), 0.0, &[("linux", 400.0)]);

    assert_eq!(
        judge(350.0, &b, "linux"),
        Some(Miss::OverLimit { limit: 300.0 })
    );
}

#[test]
fn r4_the_noise_allowance_covers_a_metric_near_the_clock_resolution() {
    let b = budget(None, 0.3, &[("linux", 0.03)]);

    assert_eq!(judge(0.2, &b, "linux"), None);
    assert!(judge(0.4, &b, "linux").is_some());
}

#[test]
fn r5_the_median_ignores_one_outlier_and_averages_the_middle_pair() {
    assert_eq!(median(&[9.0, 1000.0, 11.0]), 11.0);
    assert_eq!(median(&[1.0, 2.0, 3.0, 4.0]), 2.5);
}

#[test]
fn r6_a_platform_without_a_baseline_is_parked_to_the_limit_only() {
    let b = budget(Some(300.0), 0.0, &[("linux", 10.0)]);

    assert_eq!(judge(299.0, &b, "macos"), None);
    assert_eq!(
        judge(301.0, &b, "macos"),
        Some(Miss::OverLimit { limit: 300.0 })
    );
}

#[test]
fn r7_a_budget_for_a_metric_that_was_not_measured_is_an_error() {
    let budgets = BTreeMap::from([("cold_start_ms".to_string(), budget(Some(300.0), 0.0, &[]))]);

    assert!(judge_all(&report("linux", &[]), &budgets).is_err());
    assert_eq!(
        judge_all(&report("linux", &[("cold_start_ms", 20.0)]), &budgets),
        Ok(Outcome {
            misses: vec![],
            skipped: vec![]
        })
    );
}

fn class(key: &str) -> perf::machine::Class {
    perf::machine::Class {
        key: key.into(),
        provenance: "test".into(),
        machine: Default::default(),
    }
}

fn committed() -> Budgets {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/budgets.json");

    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn os_of(key: &str) -> &str {
    key.split('-').next().unwrap()
}

fn next_up(value: f64) -> f64 {
    f64::from_bits(value.to_bits() + 1)
}

#[test]
fn r8_the_committed_limits_are_rule_sevens_budgets() {
    let budgets = committed();

    assert_eq!(budgets["cold_start_ms"].limit, Some(300.0));
    assert_eq!(budgets["cold_plugin_materialization_ms"].limit, Some(300.0));
    assert_eq!(budgets["rss_extra_mb"].limit, Some(150.0));
    assert_eq!(budgets["panel_click_p95_ms"].limit, Some(50.0));
    assert_eq!(budgets["write_to_output_p95_ms"].limit, Some(16.0));
}

#[test]
fn r8_every_committed_baseline_gates_within_fifteen_percent_and_the_rest_have_a_limit() {
    for (name, budget) in committed() {
        if budget.baseline.is_empty() {
            assert!(
                budget.limit.is_some(),
                "{name} has neither a baseline nor a limit"
            );
        }

        for (os, baseline) in &budget.baseline {
            let ceiling = baseline * 1.10 + budget.noise;

            assert!(
                ceiling <= baseline * 1.15,
                "{name} on {os}: ceiling {ceiling} is more than 15% over {baseline}"
            );
        }
    }
}

#[test]
fn r8_committed_max_load_per_cpu_pins_the_thresholds_and_exempts_memory_only() {
    let budgets = committed();
    let recorded = [
        ("cold_plugin_materialization_ms", "linux", 2.0),
        ("cold_start_ms", "macos", 0.45),
        ("write_to_output_p95_ms", "linux", 2.0),
        ("write_to_output_p95_ms", "macos", 0.45),
        ("terminal_write_p95_ms", "linux", 2.0),
        ("terminal_write_p95_ms", "macos", 0.45),
        ("rail_tree_40_p95_ms", "linux", 2.0),
        ("rail_tree_40_p95_ms", "macos", 0.45),
        ("ping_p95_ms", "linux", 2.0),
    ];
    let committed_count: usize = budgets.values().map(|b| b.max_load_per_cpu.len()).sum();

    assert_eq!(
        committed_count,
        recorded.len(),
        "a max_load_per_cpu threshold was added or removed"
    );

    for (name, os, value) in recorded {
        assert_eq!(
            budgets[name].max_load_per_cpu.get(os),
            Some(&value),
            "{name} on {os}"
        );
    }

    for (name, budget) in &budgets {
        if !name.ends_with("_ms") {
            assert!(
                budget.max_load_per_cpu.is_empty(),
                "{name} is not a time metric and must stay exempt from the load threshold"
            );
            continue;
        }

        for key in budget.baseline.keys() {
            let os = os_of(key);

            assert!(
                budget.max_load_per_cpu.contains_key(os),
                "{name} has a baseline for {os} but no max_load_per_cpu threshold"
            );
        }

        for os in budget.max_load_per_cpu.keys() {
            assert!(
                budget.baseline.keys().any(|key| os_of(key) == os),
                "{name} names a max_load_per_cpu threshold for {os} with no baseline there"
            );
        }
    }
}

#[test]
fn r9_a_value_at_a_committed_limit_passes_and_the_next_one_fails() {
    for (name, budget) in committed() {
        let Some(limit) = budget.limit else { continue };

        assert_eq!(judge(limit, &budget, "none"), None, "{name} at its limit");
        assert_eq!(
            judge(next_up(limit), &budget, "none"),
            Some(Miss::OverLimit { limit }),
            "{name} just over"
        );
    }
}

#[test]
fn r9_the_regression_ceiling_is_inclusive_and_exact_at_the_float_edge() {
    let b = budget(None, 0.0, &[("linux", 100.0)]);
    let ceiling = 100.0 * 1.10;

    assert_eq!(ceiling, 110.00000000000001);
    assert_eq!(judge(ceiling, &b, "linux"), None);
    assert!(judge(next_up(ceiling), &b, "linux").is_some());
}

#[test]
fn r8_the_committed_baselines_are_the_recorded_values() {
    let recorded = [
        ("cold_plugin_materialization_ms", "linux-7763", 11.940635),
        ("cold_start_ms", "macos", 7.1),
        ("rss_extra_mb", "linux-boxd", 1.6),
        ("rss_extra_mb", "macos", 3.1),
        ("write_to_output_p95_ms", "linux-boxd", 0.066),
        ("write_to_output_p95_ms", "macos", 0.056),
        ("terminal_write_p95_ms", "linux-boxd", 0.055),
        ("terminal_write_p95_ms", "macos", 0.0365),
        ("ping_p95_ms", "linux-boxd", 0.025),
        ("rail_tree_40_p95_ms", "linux-boxd", 0.265),
        ("rail_tree_40_p95_ms", "macos", 0.1345),
    ];
    let budgets = committed();
    let committed_count: usize = budgets.values().map(|budget| budget.baseline.len()).sum();

    assert_eq!(
        committed_count,
        recorded.len(),
        "a baseline was added or removed"
    );

    for (name, os, value) in recorded {
        assert_eq!(
            budgets[name].baseline.get(os),
            Some(&value),
            "{name} on {os}"
        );
    }
}

#[test]
fn q11_perf_reports_cold_plugin_materialization_and_fails_an_over_budget_median() {
    let mut budgets = committed();
    budgets.retain(|name, _| name == "cold_plugin_materialization_ms");
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("perf.json");
    let passed = perf::gate::conclude(
        BTreeMap::from([("cold_plugin_materialization_ms".to_string(), vec![331.0])]),
        vec![0.0],
        &budgets,
        None,
        &out,
    )
    .unwrap();
    assert!(!passed);
    let report: Report = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
    assert_eq!(report.metrics["cold_plugin_materialization_ms"], 331.0);
    let outcome = judge_all(&report, &budgets).unwrap();
    let lines = perf::gate::render(&report, &outcome, &out);
    assert!(
        lines
            .iter()
            .any(|line| line.contains("cold_plugin_materialization_ms"))
    );
}

#[test]
fn q11_cold_plugin_materialization_rejects_a_release_regression_below_the_hard_limit() {
    let mut budgets = committed();
    budgets.retain(|name, _| name == "cold_plugin_materialization_ms");
    let outcome = judge_all(
        &Report {
            class: Some(class("linux-7763")),
            ..report("linux", &[("cold_plugin_materialization_ms", 13.5)])
        },
        &budgets,
    )
    .unwrap();
    assert!(outcome.skipped.is_empty());
    assert!(
        matches!(outcome.misses.as_slice(), [(name, Miss::Regressed { .. })] if name == "cold_plugin_materialization_ms")
    );
}

#[path = "support/baseline.rs"]
mod baseline;

#[test]
fn r26_committed_baseline_edits_have_same_host_evidence() {
    baseline::committed(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .as_path(),
    )
    .unwrap();
}

#[path = "support/baseline_cases.rs"]
mod baseline_cases;
