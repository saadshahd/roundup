#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
use std::path::PathBuf;
use std::process::Stdio;

fn rupd() -> PathBuf {
    let bin = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("rupd");
    assert!(bin.is_file(), "build rupd before running R12298");
    bin
}

fn release_rupd() -> Option<PathBuf> {
    let bin = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../target/release/rupd"
    ));
    bin.is_file().then_some(bin)
}

fn limit() -> f64 {
    let budgets: serde_json::Value = serde_json::from_str(include_str!("../budgets.json")).unwrap();
    budgets["misspelt_search_p95_ms"]["limit"].as_f64().unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn r12298_a_misspelt_word_stays_under_16_ms_p95() {
    assert_eq!(limit(), 16.0);
    let release = release_rupd();
    let daemon = release.clone().unwrap_or_else(rupd);
    let sample = perf::measure::one_run(
        &daemon,
        &daemon,
        20,
        Stdio::null(),
        Some("misspelt_search_p95_ms"),
    )
    .await
    .unwrap();
    let p95 = sample["misspelt_search_p95_ms"];
    assert!(p95 > 0.0, "misspelt_search_p95_ms was not measured");
    assert!(
        release.is_none() || p95 < limit(),
        "misspelt_search_p95_ms p95 {p95:.1} ms, over {} ms",
        limit()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn r12298_a_word_that_matches_takes_no_nearest_word_scan() {
    let run = perf::measure::search_p95s(&rupd(), 20).await.unwrap();
    assert!(
        run.misspelt_scans > 0,
        "a misspelt word took no nearest-word scan, so the count proves nothing"
    );
    assert_eq!(
        run.matching_scans, 0,
        "a matching word took {} nearest-word scans",
        run.matching_scans
    );
}
