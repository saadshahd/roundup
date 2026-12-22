#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::cell::Cell;
use std::io;
use std::time::Duration;

use perf::budget::median;
use perf::measure::paced_writes;

const CAP: usize = 16;

#[tokio::test]
async fn r15_a_thousand_writes_never_leave_more_than_one_unread_and_time_only_the_write() {
    let unread = Cell::new(0);
    let most = Cell::new(0);

    let taken = paced_writes(
        async || {
            if unread.get() >= CAP {
                return Err(io::Error::other("terminal 11 is not reading its input"));
            }
            unread.set(unread.get() + 1);
            most.set(most.get().max(unread.get()));
            Ok(())
        },
        async || {
            tokio::time::sleep(Duration::from_millis(1)).await;
            unread.set(unread.get() - 1);
            Ok(())
        },
        1000,
    )
    .await
    .unwrap();

    assert_eq!(taken.len(), 1000);
    assert_eq!(most.get(), 1);
    assert!(
        median(&taken) < 1.0,
        "a write's time includes its 1 ms echo: median {}",
        median(&taken)
    );
}
