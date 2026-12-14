use std::time::Duration;

use crate::conn::Conn;
use crate::error::Error;
use crate::stream::{CHANNEL_QUEUE, MAX_ORPHAN_BYTES, streams};
use crate::types::Ev;
use crate::wire::{CLOSE, CREDIT, DATA, MAX_FRAME, frame, read_frame};
use bytes::{Bytes, BytesMut};
use serde_json::Value;
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, duplex};
use tokio::sync::oneshot;

fn header(len: u32) -> Vec<u8> {
    let mut h = vec![0u8; 5];
    h.extend_from_slice(&len.to_le_bytes());
    h
}

#[tokio::test]
async fn mc47_an_oversized_frame_is_a_protocol_error() {
    let mut r = &header(u32::MAX)[..];
    match read_frame(&mut r, &mut BytesMut::new()).await {
        Err(Error::Protocol(m)) => assert!(m.contains(&u32::MAX.to_string())),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn mc47_a_frame_at_the_cap_is_read() {
    let mut bytes = header(MAX_FRAME as u32);
    bytes.extend((0..MAX_FRAME).map(|i| (i % 251) as u8));
    let mut r = &bytes[..];
    let mut p = BytesMut::new();
    read_frame(&mut r, &mut p).await.unwrap();
    assert!(p.iter().enumerate().all(|(i, b)| *b == (i % 251) as u8) && p.len() == MAX_FRAME);
}

#[test]
fn tf8931b_herdr_frame_reuses_one_buffer() {
    let chunk: Vec<u8> = (0..8192).map(|n| n as u8).collect();
    let chunk_len = chunk.len() as u64;
    let wire = [frame(3, DATA, &chunk), frame(3, DATA, &chunk)].concat();
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut r = &wire[..];
    let mut buf = BytesMut::new();
    rt.block_on(read_frame(&mut r, &mut buf)).unwrap();
    let before = buf.as_ptr();
    let mut event = None;
    let counted = allocation_counter::measure(|| {
        rt.block_on(read_frame(&mut r, &mut buf)).unwrap();
        event = Some(Ev::Data(buf.split().freeze()));
    });
    assert_eq!(event, Some(Ev::Data(Bytes::from(chunk))));
    assert!(counted.bytes_max < chunk_len);
    assert!(matches!(&event, Some(Ev::Data(d)) if d.as_ptr() == before));
}

#[tokio::test]
async fn tf8931c_credit_waits_for_the_consumer_and_the_channel_is_bounded() {
    let total = CHANNEL_QUEUE + 10;
    let (conn, core_r) = {
        let (mac_r, mut core_w) = duplex(1 << 20);
        let (core_r, mac_w) = duplex(1 << 20);
        let core = tokio::spawn(async move {
            let mut r = tokio::io::BufReader::new(core_r);
            let mut line = String::new();
            r.read_line(&mut line).await.unwrap();
            let hello = r#"{"id":0,"jsonrpc":"2.0","result":{"generation":1,"version":"0.1.21","methods":[]}}"#;
            core_w
                .write_all(format!("{hello}\n").as_bytes())
                .await
                .unwrap();
            let mut h = [0u8; 9];
            r.read_exact(&mut h).await.unwrap();
            let len = u32::from_le_bytes([h[5], h[6], h[7], h[8]]) as usize;
            let mut body = vec![0u8; len];
            r.read_exact(&mut body).await.unwrap();
            let id = serde_json::from_slice::<Value>(&body).unwrap()["id"].clone();
            let reply = json!({"jsonrpc":"2.0","id":id,"result":{"channel":3}});
            core_w
                .write_all(&frame(0, DATA, &serde_json::to_vec(&reply).unwrap()))
                .await
                .unwrap();
            for _ in 0..total {
                core_w.write_all(&frame(3, DATA, b"x")).await.unwrap();
            }
            core_w.flush().await.unwrap();
            (r, core_w)
        });
        (
            Conn::over(mac_r, mac_w, Duration::from_secs(5))
                .await
                .unwrap(),
            core,
        )
    };
    let mut stream = conn.attach("t", 80, 24, 0).await.unwrap();
    let (mut core_r, _core_w) = core_r.await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let mut p = BytesMut::new();
    let nothing =
        tokio::time::timeout(Duration::from_millis(100), read_frame(&mut core_r, &mut p)).await;
    assert!(
        nothing.is_err(),
        "credit returned before the viewer took a frame"
    );
    assert!(stream.rx.len() <= CHANNEL_QUEUE);
    for _ in 0..3 {
        assert_eq!(
            stream.next().await,
            Some(Ev::Data(Bytes::from_static(b"x")))
        );
        assert_eq!(read_frame(&mut core_r, &mut p).await.unwrap(), (3, CREDIT));
    }
    for _ in 3..total {
        assert_eq!(
            stream.next().await,
            Some(Ev::Data(Bytes::from_static(b"x")))
        );
    }
}

async fn closed_conn() -> Conn {
    let (mac_r, mut core_w) = duplex(1 << 16);
    let (core_r, mac_w) = duplex(1 << 16);
    let core = tokio::spawn(async move {
        let mut r = tokio::io::BufReader::new(core_r);
        let mut line = String::new();
        r.read_line(&mut line).await.unwrap();
        let hello =
            r#"{"id":0,"jsonrpc":"2.0","result":{"generation":1,"version":"0.1.21","methods":[]}}"#;
        core_w
            .write_all(format!("{hello}\n").as_bytes())
            .await
            .unwrap();
    });
    let conn = Conn::over(mac_r, mac_w, Duration::from_secs(5))
        .await
        .unwrap();
    core.await.unwrap();
    // A waiter fails once the reader has cleared `pending`, so `closed` is set after it.
    if let Ok(rx) = conn.register(0) {
        assert!(rx.await.is_err());
    }
    conn
}

#[tokio::test]
async fn mc48_a_call_after_the_pipe_closed_is_closed_not_timed_out() {
    let conn = closed_conn().await;
    let t = std::time::Instant::now();
    assert!(matches!(
        conn.call("machine.list", json!({})).await,
        Err(Error::Closed)
    ));
    assert!(t.elapsed() < Duration::from_secs(1));
}

#[tokio::test]
async fn mc48_a_call_registered_after_the_clear_is_closed() {
    let conn = closed_conn().await;
    assert!(matches!(conn.register(99), Err(Error::Closed)));
}

/// A conn over a fake core that answers hello, then runs `script` on its write side.
async fn core_conn<F, Fut>(script: F) -> (Conn, tokio::task::JoinHandle<()>)
where
    F: FnOnce(tokio::io::DuplexStream, tokio::io::DuplexStream) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send,
{
    core_conn_sized(1 << 20, script).await
}

/// [`core_conn`] over pipes that hold `pipe` bytes each way.
async fn core_conn_sized<F, Fut>(pipe: usize, script: F) -> (Conn, tokio::task::JoinHandle<()>)
where
    F: FnOnce(tokio::io::DuplexStream, tokio::io::DuplexStream) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send,
{
    let (mac_r, mut core_w) = duplex(pipe);
    let (core_r, mac_w) = duplex(pipe);
    let (ready_tx, ready_rx) = oneshot::channel();
    let core = tokio::spawn(async move {
        let mut r = tokio::io::BufReader::new(core_r);
        let mut line = String::new();
        r.read_line(&mut line).await.unwrap();
        let hello =
            r#"{"id":0,"jsonrpc":"2.0","result":{"generation":1,"version":"0.1.21","methods":[]}}"#;
        core_w
            .write_all(format!("{hello}\n").as_bytes())
            .await
            .unwrap();
        let _ = ready_rx.await;
        script(core_w, r.into_inner()).await;
    });
    let conn = Conn::over(mac_r, mac_w, Duration::from_secs(5))
        .await
        .unwrap();
    let _ = ready_tx.send(());
    (conn, core)
}

async fn unclaimed_settles(conn: &Conn, want: impl Fn((usize, usize)) -> bool) -> (usize, usize) {
    for _ in 0..100_000 {
        let h = streams(&conn.channels).unclaimed();
        if want(h) {
            return h;
        }
        tokio::task::yield_now().await;
    }
    streams(&conn.channels).unclaimed()
}

#[tokio::test]
async fn mc17_orphans_freed_on_connection_drop() {
    let (conn, core) = core_conn(|mut w, _r| async move {
        w.write_all(&frame(5, DATA, b"a")).await.unwrap();
        w.write_all(&frame(6, DATA, b"b")).await.unwrap();
        w.flush().await.unwrap();
        // Hold the pipe open until the test has looked, then drop it.
        tokio::time::sleep(Duration::from_millis(500)).await;
    })
    .await;
    assert_eq!(unclaimed_settles(&conn, |h| h == (2, 2)).await, (2, 2));
    core.await.unwrap();
    assert_eq!(unclaimed_settles(&conn, |h| h.0 == 0).await, (0, 0));
}

#[tokio::test]
async fn mc27_a_closed_unclaimed_channel_is_freed_on_connection_drop() {
    let (conn, core) = core_conn(|mut w, _r| async move {
        w.write_all(&frame(5, DATA, b"a")).await.unwrap();
        w.write_all(&frame(5, CLOSE, b"{}")).await.unwrap();
        w.flush().await.unwrap();
        tokio::time::sleep(Duration::from_millis(500)).await;
    })
    .await;
    // The CLOSE is kept with the frame, a frame of no bytes.
    assert_eq!(unclaimed_settles(&conn, |h| h == (2, 1)).await, (2, 1));
    core.await.unwrap();
    assert_eq!(unclaimed_settles(&conn, |h| h.0 == 0).await, (0, 0));
}

#[tokio::test]
async fn mc27_close_before_the_attach_reply_reaches_the_stream() {
    let (conn, _core) = core_conn(|mut w, mut r| async move {
        let mut buf = [0u8; 512];
        let n = r.read(&mut buf).await.unwrap();
        let id = serde_json::from_slice::<Value>(&buf[9..n]).unwrap()["id"].clone();
        w.write_all(&frame(3, DATA, b"one")).await.unwrap();
        w.write_all(&frame(3, CLOSE, br#"{"exit_code":0}"#))
            .await
            .unwrap();
        let reply = json!({"jsonrpc":"2.0","id":id,"result":{"channel":3}});
        let body = serde_json::to_vec(&reply).unwrap();
        w.write_all(&frame(0, DATA, &body)).await.unwrap();
        w.flush().await.unwrap();
        tokio::time::sleep(Duration::from_secs(2)).await;
    })
    .await;
    let mut stream = conn.attach("t", 80, 24, 0).await.unwrap();
    assert_eq!(
        stream.next().await,
        Some(Ev::Data(Bytes::from_static(b"one")))
    );
    assert_eq!(stream.next().await, Some(Ev::Close(json!({"exit_code":0}))));
    assert_eq!(streams(&conn.channels).unclaimed(), (0, 0));
}

#[tokio::test]
async fn mc17_unclaimed_frames_are_bounded() {
    let chunk = vec![7u8; 1 << 20];
    let (conn, _core) = core_conn(move |mut w, _r| async move {
        for i in 0..6u32 {
            w.write_all(&frame(10 + i % 2, DATA, &chunk)).await.unwrap();
        }
        w.flush().await.unwrap();
        tokio::time::sleep(Duration::from_secs(5)).await;
    })
    .await;
    assert_eq!(
        unclaimed_settles(&conn, |h| h.1 >= MAX_ORPHAN_BYTES).await,
        (4, MAX_ORPHAN_BYTES)
    );
}

#[tokio::test]
async fn mc17_attach_after_first_paint_gets_frames_in_order() {
    let (conn, _core) = core_conn(|mut w, mut r| async move {
        let mut buf = [0u8; 512];
        let n = r.read(&mut buf).await.unwrap();
        let id = serde_json::from_slice::<Value>(&buf[9..n]).unwrap()["id"].clone();
        w.write_all(&frame(3, DATA, b"one")).await.unwrap();
        w.write_all(&frame(3, DATA, b"two")).await.unwrap();
        let reply = json!({"jsonrpc":"2.0","id":id,"result":{"channel":3}});
        let body = serde_json::to_vec(&reply).unwrap();
        w.write_all(&frame(0, DATA, &body)).await.unwrap();
        w.flush().await.unwrap();
        tokio::time::sleep(Duration::from_secs(2)).await;
    })
    .await;
    let mut stream = conn.attach("t", 80, 24, 0).await.unwrap();
    assert_eq!(
        stream.next().await,
        Some(Ev::Data(Bytes::from_static(b"one")))
    );
    assert_eq!(
        stream.next().await,
        Some(Ev::Data(Bytes::from_static(b"two")))
    );
    assert_eq!(streams(&conn.channels).unclaimed(), (0, 0));
}

/// The `Conn::over` answer to a core whose `hello` names `version`.
async fn hello_from(version: &str) -> crate::Result<Conn> {
    let (mac_r, mut core_w) = duplex(1 << 16);
    let (core_r, mac_w) = duplex(1 << 16);
    let hello = format!(
        r#"{{"id":0,"jsonrpc":"2.0","result":{{"generation":1,"version":"{version}","methods":[]}}}}"#
    );
    tokio::spawn(async move {
        let mut r = tokio::io::BufReader::new(core_r);
        let mut line = String::new();
        r.read_line(&mut line).await.unwrap();
        core_w
            .write_all(format!("{hello}\n").as_bytes())
            .await
            .unwrap();
        // Hold the pipe open until the client is done with it.
        let _ = r.read_line(&mut line).await;
    });
    Conn::over(mac_r, mac_w, Duration::from_secs(5)).await
}

#[tokio::test]
async fn ch7077g_an_older_core_is_refused_naming_both_versions() {
    for old in ["0.1.19", "0.0.40", "nightly"] {
        let refused = hello_from(old).await.err().unwrap();
        let text = refused.to_string();
        assert!(matches!(refused, Error::TooOld(_)), "{old}: {text}");
        assert!(
            text.contains(old) && text.contains(crate::MIN_CORE),
            "{text}"
        );
    }
    for new in [crate::MIN_CORE, "0.1.21-rc.1", "0.2.0"] {
        assert!(hello_from(new).await.is_ok(), "{new}");
    }
}

#[tokio::test(start_paused = true)]
async fn hc9129a_idle_holder_sends_nothing_without_a_change() {
    const TERMINALS: u64 = 10;
    let (mac_r, mut core_w) = duplex(1 << 20);
    let (core_r, mac_w) = duplex(1 << 20);
    let core = tokio::spawn(async move {
        let mut r = tokio::io::BufReader::new(core_r);
        let mut line = String::new();
        r.read_line(&mut line).await.unwrap();
        let hello =
            r#"{"id":0,"jsonrpc":"2.0","result":{"generation":1,"version":"0.1.21","methods":[]}}"#;
        core_w
            .write_all(format!("{hello}\n").as_bytes())
            .await
            .unwrap();
        let mut p = BytesMut::new();
        for n in 0..TERMINALS {
            assert_eq!(read_frame(&mut r, &mut p).await.unwrap().1, DATA);
            let id = serde_json::from_slice::<Value>(&p).unwrap()["id"].clone();
            let reply = json!({"jsonrpc":"2.0","id":id,"result":{"channel":n + 1}});
            core_w
                .write_all(&frame(0, DATA, &serde_json::to_vec(&reply).unwrap()))
                .await
                .unwrap();
        }
        (r, core_w)
    });
    let conn = Conn::over(mac_r, mac_w, Duration::from_secs(5))
        .await
        .unwrap();
    let mut streams = Vec::new();
    for n in 0..TERMINALS {
        streams.push(conn.attach(&format!("t{n}"), 80, 24, 0).await.unwrap());
    }
    let (mut core_r, _core_w) = core.await.unwrap();
    let mut p = BytesMut::new();
    let sent =
        tokio::time::timeout(Duration::from_secs(300), read_frame(&mut core_r, &mut p)).await;
    assert!(
        sent.is_err(),
        "the Daemon sent a frame to an idle holder: {sent:?}"
    );
}

#[tokio::test]
async fn tf9001_unpolled_stream_does_not_block_other_channels_or_replies() {
    let total = CHANNEL_QUEUE * 2;
    let (conn, core) = core_conn(move |mut core_w, core_r| async move {
        let mut r = tokio::io::BufReader::new(core_r);
        let mut p = BytesMut::new();
        let mut attached = 0;
        while let Ok((channel, kind)) = read_frame(&mut r, &mut p).await {
            if channel != 0 || kind != DATA {
                continue;
            }
            let msg: Value = serde_json::from_slice(&p).unwrap();
            let result = if msg["method"] == "terminal.attach" {
                attached += 1;
                json!({"channel": 2 + attached})
            } else {
                json!({"machines": []})
            };
            let reply = json!({"jsonrpc":"2.0","id":msg["id"],"result":result});
            core_w
                .write_all(&frame(0, DATA, &serde_json::to_vec(&reply).unwrap()))
                .await
                .unwrap();
            if attached == 2 && msg["method"] == "terminal.attach" {
                for i in 0..total {
                    core_w.write_all(&frame(3, DATA, &[i as u8])).await.unwrap();
                }
                core_w.write_all(&frame(4, DATA, b"other")).await.unwrap();
            }
        }
    })
    .await;
    let mut slow = conn.attach("a", 80, 24, 0).await.unwrap();
    let mut other = conn.attach("b", 80, 24, 0).await.unwrap();
    let t = Duration::from_secs(2);
    assert_eq!(
        tokio::time::timeout(t, other.next()).await.unwrap(),
        Some(Ev::Data(Bytes::from_static(b"other")))
    );
    tokio::time::timeout(t, conn.call("machine.list", json!({})))
        .await
        .unwrap()
        .unwrap();
    assert!(slow.rx.len() <= CHANNEL_QUEUE);
    for i in 0..total {
        assert_eq!(
            slow.next().await,
            Some(Ev::Data(Bytes::from(vec![i as u8])))
        );
    }
    drop(conn);
    core.abort();
}

#[tokio::test]
async fn te9163b_echo_overtakes_flood_in_herdr() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    const FLOOD: usize = 300;
    let (go_tx, go_rx) = oneshot::channel::<()>();
    let (ahead_tx, ahead_rx) = oneshot::channel::<usize>();
    let (conn, core) = core_conn_sized(64, move |mut core_w, core_r| async move {
        let mut r = tokio::io::BufReader::new(core_r);
        let mut p = BytesMut::new();
        let (channel, kind) = read_frame(&mut r, &mut p).await.unwrap();
        assert_eq!((channel, kind), (0, DATA));
        let msg: Value = serde_json::from_slice(&p).unwrap();
        let reply = json!({"jsonrpc":"2.0","id":msg["id"],"result":{"channel": 3}});
        core_w
            .write_all(&frame(0, DATA, &serde_json::to_vec(&reply).unwrap()))
            .await
            .unwrap();
        for _ in 0..FLOOD {
            core_w.write_all(&frame(3, DATA, b"x")).await.unwrap();
        }
        let _ = go_rx.await;
        let mut credits = 0;
        while let Ok((channel, kind)) = read_frame(&mut r, &mut p).await {
            match (channel, kind) {
                (3, CREDIT) => credits += 1,
                (3, DATA) => break,
                _ => {}
            }
        }
        let _ = ahead_tx.send(credits);
        core_w.flush().await.ok();
    })
    .await;
    let mut flood = conn.attach("flood", 80, 24, 0).await.unwrap();
    let typed = flood.sender();
    let taken = Arc::new(AtomicUsize::new(0));
    for _ in 0..FLOOD {
        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(5), flood.next()).await,
            Ok(Some(Ev::Data(_)))
        ));
        taken.fetch_add(1, Ordering::SeqCst);
    }
    typed.send(b"k");
    let _ = go_tx.send(());
    let ahead = tokio::time::timeout(Duration::from_secs(5), ahead_rx)
        .await
        .unwrap()
        .unwrap();
    assert!(
        ahead <= 8,
        "{ahead} credit frames went to the core ahead of the typed byte"
    );
    drop(conn);
    core.abort();
}
