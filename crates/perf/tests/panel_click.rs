#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use perf::panel_click::{CLICKS, DISCARDED, click_latencies};

#[tokio::test]
async fn ep17_panel_click_p95_stays_under_50_ms() {
    let rupd = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("rupd");
    assert!(rupd.is_file(), "build rupd before testing real clicks");

    let mut taken = click_latencies(&rupd, CLICKS, DISCARDED).await.unwrap();
    assert_eq!(taken.len(), CLICKS - DISCARDED);
    taken.sort_by(f64::total_cmp);
    let p95 = taken[(taken.len() * 95).div_ceil(100) - 1];
    assert!(p95 <= 50.0, "p95 {p95} ms");
}
