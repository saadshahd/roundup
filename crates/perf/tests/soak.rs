#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use perf::soak::{SHOWN_SECONDS, sample, turns};

#[test]
fn u8892e_a_soak_shows_every_terminal_in_turn_and_samples_each_minute() {
    let all: Vec<_> = turns(2, 20).collect();
    let shown: Vec<_> = all.iter().filter_map(|turn| turn.shows).collect();
    let sampled: Vec<_> = all.iter().filter_map(|turn| turn.sampled_minute).collect();

    assert_eq!(shown.len() as u64, 120 / SHOWN_SECONDS + 1);
    assert_eq!(shown[..20], (0..20).collect::<Vec<_>>());
    assert_eq!(shown[20], 0);
    assert_eq!(sampled, [0, 1, 2]);
    assert!(turns(1, 0).all(|turn| turn.shows.is_none()));
}

#[test]
fn u8892e_a_soak_sample_without_a_figure_names_the_process() {
    let printed = "roundup [7]: 64-bit    Footprint: 45 MB (16384 bytes per page)\n";
    let taken = sample(
        3,
        Duration::from_secs(181),
        printed,
        "Footprint: 1 GB",
        printed,
    )
    .unwrap();

    assert_eq!(taken["app_mb"], 45.0);
    assert_eq!(taken["web_mb"], 1024.0);
    assert_eq!(taken["daemon_mb"], 45.0);
    assert_eq!(taken["elapsed_s"], 181);
    assert!(
        sample(3, Duration::ZERO, printed, "gone", printed)
            .unwrap_err()
            .contains("minute 3: no Footprint figure for the web view")
    );
}
