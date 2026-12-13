#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::alloc::System;

use rpc::Bus;
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

const LOG_BYTES: usize = 1_048_576;

#[test]
fn tl8932b_heap_per_terminal_is_log_plus_screen() {
    let dir = tempfile::tempdir().unwrap();
    let terminals = terminal::Terminals::open(dir.path(), Bus::new()).unwrap();
    let id = terminals.open_read_only("8932", 80, 24).unwrap();
    let mut seed = 0x8932_u64;
    let chunks: Vec<Vec<u8>> = (0..1024)
        .map(|_| {
            (0..8192)
                .map(|_| {
                    seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                    (seed >> 56) as u8
                })
                .collect()
        })
        .collect();
    let region = Region::new(ALLOCATOR);
    for chunk in &chunks {
        terminals.append(&id, chunk).unwrap();
    }
    let stats = region.change();
    let growth = stats
        .bytes_allocated
        .saturating_sub(stats.bytes_deallocated);
    let screen = (24 + 1000) * 80 * 64;
    assert!(
        growth <= LOG_BYTES + screen + 64 * 1024,
        "an 8 MiB feed grew the heap by {growth}"
    );
}
