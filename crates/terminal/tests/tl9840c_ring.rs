#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
use std::alloc::System;
use std::time::Duration;

use rpc::Bus;
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};
use terminal::{Output, OutputStream, Terminals};

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

const CHUNK: usize = 8192;
const CHUNKS: usize = 384;
const RETAINED: u64 = 1_048_576;

fn seeded(chunks: usize) -> Vec<u8> {
    let mut rng = fastrand::Rng::with_seed(9840);
    (0..chunks * CHUNK).map(|_| rng.u8(b' '..=b'~')).collect()
}

async fn read_to(stream: &mut OutputStream, end: u64, seed: &[u8]) -> (u64, u64) {
    let (mut gapped, mut got) = (0, 0);
    let mut at = stream.start();
    tokio::time::timeout(Duration::from_secs(30), async {
        while stream.start() < end {
            match stream.next().await.expect("the stream is open") {
                Output::Gap { from, to } => {
                    assert_eq!(from, at, "a gap starts where the last read ended");
                    gapped += to - from;
                    at = to;
                }
                Output::Bytes { offset, bytes } => {
                    assert_eq!(offset, at, "bytes continue where the last read ended");
                    assert_eq!(&bytes[..], &seed[offset as usize..][..bytes.len()]);
                    got += bytes.len() as u64;
                    at += bytes.len() as u64;
                }
            }
        }
    })
    .await
    .expect("each subscriber reaches the end");
    assert_eq!(at, end);
    (gapped, got)
}

fn append_all(terminals: &Terminals, id: &str, seed: &[u8], chunks: std::ops::Range<usize>) {
    for chunk in chunks {
        terminals
            .append(id, &seed[(chunk % CHUNKS) * CHUNK..][..CHUNK])
            .unwrap();
    }
}

fn allocations(terminals: &Terminals, id: &str, seed: &[u8]) -> usize {
    let region = Region::new(ALLOCATOR);
    append_all(terminals, id, seed, CHUNKS..CHUNKS + 1000);
    region.change().allocations
}

#[tokio::test(flavor = "current_thread")]
async fn tl9840c_chunks_are_stored_once() {
    let dir = tempfile::tempdir().unwrap();
    let terminals = Terminals::open(dir.path(), Bus::new()).unwrap();
    let seed = seeded(CHUNKS);
    let total = seed.len() as u64;

    let id = terminals.open_read_only("9840", 80, 24).unwrap();
    let mut streams = Vec::new();
    let mut fed = 0;
    for chunk in [0, 96, 192, 288] {
        append_all(&terminals, &id, &seed, fed..chunk);
        fed = chunk;
        streams.push(terminals.subscribe_output(&id).unwrap());
    }
    append_all(&terminals, &id, &seed, fed..CHUNKS);

    for (n, stream) in streams.iter_mut().enumerate() {
        let begins = (n * 96 * CHUNK) as u64;
        assert_eq!(stream.start(), begins);
        let (gapped, got) = read_to(stream, total, &seed).await;
        assert_eq!(
            gapped + got,
            total - begins,
            "subscriber {n} sees every offset"
        );
        assert_eq!(
            gapped,
            (total - RETAINED).saturating_sub(begins),
            "subscriber {n} is told which bytes it lost"
        );
    }

    let quiet = terminals.open_read_only("9840", 80, 24).unwrap();
    append_all(&terminals, &quiet, &seed, 0..CHUNKS);
    let without = allocations(&terminals, &quiet, &seed);
    let with = allocations(&terminals, &id, &seed);
    assert_eq!(
        with,
        without,
        "4 subscribers cost {} allocations over 1000 chunks",
        with.abs_diff(without)
    );
    drop(streams);
}
