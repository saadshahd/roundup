//! Random bytes: a stream per process, fixed by the seed and by which process of the world it is.

use crate::page;
use std::sync::atomic::{
    AtomicU64,
    Ordering::{Relaxed, SeqCst},
};

static STATE: AtomicU64 = AtomicU64::new(0);

pub fn enter() {
    let page = page();
    let ordinal = page.processes.fetch_add(1, SeqCst) + 1;
    STATE.store(page.seed.load(Relaxed) ^ mix(ordinal), Relaxed);
}

const fn mix(value: u64) -> u64 {
    let value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

/// The next number of the stream (SplitMix64).
pub fn next() -> u64 {
    page();
    mix(STATE
        .fetch_add(0x9e37_79b9_7f4a_7c15, Relaxed)
        .wrapping_add(0x9e37_79b9_7f4a_7c15))
}

pub unsafe fn fill(buffer: *mut u8, len: usize) {
    for start in (0..len).step_by(8) {
        let bytes = next().to_le_bytes();
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer.add(start), (len - start).min(8))
        };
    }
}

export! {
    fn getrandom(buffer: *mut u8, len: usize, _flags: u32) -> isize {
        fill(buffer, len);
        len as isize
    }

    fn getentropy(buffer: *mut u8, len: usize) -> i32 {
        fill(buffer, len);
        0
    }

    fn arc4random() -> u32 {
        next() as u32
    }

    fn arc4random_buf(buffer: *mut u8, len: usize) {
        fill(buffer, len);
    }

    fn arc4random_uniform(bound: u32) -> u32 {
        if bound == 0 { 0 } else { (next() % u64::from(bound)) as u32 }
    }
}
