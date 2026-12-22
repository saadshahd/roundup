#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::path::Path;

use perf::budget::{Miss, Outcome, Report, judge_all};
use perf::felt::{echo_over_plain, parse_footprint_mb, webview_over_limit};
use perf::gate::read_budgets;

fn budgets(file: &str) -> perf::budget::Budgets {
    read_budgets(&Path::new(env!("CARGO_MANIFEST_DIR")).join(file)).unwrap()
}

#[test]
fn fc8936c_idle_cpu_limit_is_one_percent_of_a_core() {
    assert_eq!(budgets("budgets.json")["idle_cpu_percent"].limit, Some(1.0));
}

#[test]
fn fc8936d_echo_budget_is_the_difference_to_a_plain_terminal() {
    let keystroke = &budgets("keystroke-budgets.json")["keystroke_p95_ms"];

    assert_eq!(keystroke.limit, Some(2.0));
    assert_eq!(echo_over_plain(5.0, 3.0, keystroke), None);
    assert_eq!(
        echo_over_plain(5.1, 3.0, keystroke),
        Some(Miss::OverLimit { limit: 2.0 })
    );
    assert_eq!(echo_over_plain(16.2, 14.2, keystroke), None);
}

fn footprint(mb: u32) -> String {
    format!("roundup Web Content [39120]: 64-bit    Footprint: {mb} MB (16384 bytes per page)\n")
}

#[test]
fn fc8936e_the_webview_footprint_budget_fails_above_400_mb() {
    let all = budgets("budgets.json");
    let budget = &all["webview_footprint_mb"];

    assert_eq!(budget.limit, Some(400.0));
    assert_eq!(webview_over_limit(&footprint(399), budget), Ok(None));
    assert_eq!(
        webview_over_limit(&footprint(401), budget),
        Ok(Some(Miss::OverLimit { limit: 400.0 }))
    );
    assert_eq!(parse_footprint_mb("Footprint: 1.5 GB"), Some(1536.0));
    assert!(webview_over_limit("no figure", budget).is_err());

    let report = |mb: f64| Report {
        os: "macos".into(),
        class: None,
        cpus: 1,
        runs: 1,
        loads: vec![0.0],
        metrics: BTreeMap::from([("webview_footprint_mb".to_string(), mb)]),
        per_run: BTreeMap::new(),
        skipped: Vec::new(),
    };
    let only_webview: perf::budget::Budgets = all
        .into_iter()
        .filter(|(name, _)| name == "webview_footprint_mb")
        .collect();

    assert_eq!(
        judge_all(&report(399.0), &only_webview),
        Ok(Outcome {
            misses: vec![],
            skipped: vec![]
        })
    );
    assert_eq!(
        judge_all(&report(401.0), &only_webview).unwrap().misses,
        vec![(
            "webview_footprint_mb".to_string(),
            Miss::OverLimit { limit: 400.0 }
        )]
    );
}
