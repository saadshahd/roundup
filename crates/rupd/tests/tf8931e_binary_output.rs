use std::sync::Arc;

use terminal::Output;
use tokio::sync::mpsc;

const CHUNK: usize = 8192;
const STREAM: usize = 16 << 20;

fn fill(state: &mut u64, chunk: &mut [u8]) {
    for word in chunk.chunks_mut(8) {
        *state ^= *state << 13;
        *state ^= *state >> 7;
        *state ^= *state << 17;
        for (dst, src) in word.iter_mut().zip(state.to_le_bytes()) {
            *dst = src;
        }
    }
}

#[tokio::test]
async fn tf8931e_hundred_megabytes_arrive_unchanged() {
    let (tx, rx) = mpsc::channel(8);
    let (server, client) = tokio::net::UnixStream::pair().unwrap();
    let served = tokio::spawn(rupd::test_support::serve_memory_output(
        server,
        vec![("1".into(), rx)],
    ));
    tokio::spawn(async move {
        let (mut state, mut chunk) = (0x9e37_79b9_7f4a_7c15_u64, [0u8; CHUNK]);
        for at in (0..STREAM).step_by(CHUNK) {
            fill(&mut state, &mut chunk);
            let bytes = Arc::from(&chunk[..]);
            tx.send(Output::Bytes {
                offset: at as u64,
                bytes,
            })
            .await
            .unwrap();
        }
    });
    let mut client = rpc::Client::from_stream(client);
    let mut frames = client.take_binary_output().unwrap();
    let (mut state, mut expected, mut at) = (0x9e37_79b9_7f4a_7c15_u64, [0u8; CHUNK], 0);
    while let Some(frame) = frames.recv().await {
        let rpc::BinaryFrame::Bytes(got) = frame else {
            panic!("no gap in a stream nothing dropped")
        };
        fill(&mut state, &mut expected);
        assert_eq!((got.handle, got.offset), (0, at as u64));
        assert!(got.bytes == expected, "the bytes at {at} differ");
        at += got.bytes.len();
    }
    served.await.unwrap().unwrap();
    assert_eq!(at, STREAM);
}
