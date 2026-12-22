#![allow(clippy::unwrap_used)]

use std::alloc::System;

use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

const MB: usize = 1024 * 1024;

#[test]
fn hd8493h_a_stack_sample_gives_its_memory_back() {
    let region = Region::new(ALLOCATOR);
    let guard = pprof::ProfilerGuardBuilder::default()
        .frequency(100)
        .build()
        .unwrap();
    drop(guard.report().build_unresolved().unwrap());
    drop(guard);

    let used = region.change();
    assert!(used.bytes_allocated < 16 * MB, "{used:?}");
    assert!(
        used.bytes_allocated.saturating_sub(used.bytes_deallocated) < 8 * MB,
        "{used:?}"
    );
}
