use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};

use rpc::RpcError;
use tauri::ipc::InvokeResponseBody;
use tokio::sync::{mpsc, watch};

use crate::Unpoisoned;

pub const WAITING_MESSAGES: usize = 64;

pub type PageSender = mpsc::Sender<InvokeResponseBody>;

struct Unread {
    waiting: mpsc::Receiver<InvokeResponseBody>,
    sent: Vec<InvokeResponseBody>,
    batches: u64,
}

#[derive(Clone)]
struct PageStream {
    unread: Arc<tokio::sync::Mutex<Unread>>,
    kept: Arc<watch::Sender<()>>,
}

type Key = (String, String);

#[derive(Default)]
pub(crate) struct PageStreams(Mutex<HashMap<Key, PageStream>>);

impl PageStreams {
    pub async fn serve<T, Started: Future<Output = Result<T, RpcError>>>(
        &self,
        window: &str,
        stream: &str,
        start: impl FnOnce(PageSender) -> Started,
    ) -> Result<T, RpcError> {
        let key = (window.to_owned(), stream.to_owned());
        let (page, waiting) = mpsc::channel(WAITING_MESSAGES);
        let opened = PageStream {
            unread: Arc::new(tokio::sync::Mutex::new(Unread {
                waiting,
                sent: Vec::new(),
                batches: 0,
            })),
            kept: Arc::new(watch::Sender::new(())),
        };
        self.0.lock().unpoisoned().insert(key.clone(), opened);
        let started = start(page).await;
        if started.is_err() {
            self.0.lock().unpoisoned().remove(&key);
        }
        started
    }

    pub async fn read(&self, window: &str, stream: &str, batch: u64) -> Result<Vec<u8>, RpcError> {
        let key = (window.to_owned(), stream.to_owned());
        let gone = || RpcError::internal(format!("this window has no stream {stream}"));
        let (unread, mut kept) = {
            let streams = self.0.lock().unpoisoned();
            let found = streams.get(&key).ok_or_else(gone)?;
            (Arc::clone(&found.unread), found.kept.subscribe())
        };
        let answer = async {
            let mut unread = unread.lock().await;
            if unread.batches == batch {
                unread.sent = Vec::new();
                let mut next = Vec::new();
                if unread.waiting.recv_many(&mut next, WAITING_MESSAGES).await == 0 {
                    self.0.lock().unpoisoned().remove(&key);
                }
                unread.sent = next;
                unread.batches += 1;
            } else if unread.batches != batch + 1 {
                return Err(RpcError::internal(format!(
                    "the window asked for batch {batch} of a stream that sent {}",
                    unread.batches
                )));
            }
            Ok(encoded(&unread.sent))
        };
        tokio::select! {
            biased;
            answer = answer => answer,
            _ = kept.changed() => Err(gone()),
        }
    }

    pub fn forget(&self, window: &str) {
        self.0
            .lock()
            .unpoisoned()
            .retain(|(label, _), _| label != window);
    }
}

fn encoded(messages: &[InvokeResponseBody]) -> Vec<u8> {
    let parts = messages.iter().map(|message| match message {
        InvokeResponseBody::Raw(bytes) => (0, bytes.as_slice()),
        InvokeResponseBody::Json(json) => (1, json.as_bytes()),
    });
    let mut batch = Vec::with_capacity(parts.clone().map(|(_, bytes)| 9 + bytes.len()).sum());
    for (kind, bytes) in parts {
        batch.push(kind);
        batch.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        batch.extend_from_slice(bytes);
    }
    batch
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json(text: &str) -> InvokeResponseBody {
        InvokeResponseBody::Json(text.into())
    }

    async fn open(streams: &PageStreams) -> PageSender {
        streams
            .serve("main", "s", |page| async { Ok(page) })
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn oe14_a_repeated_read_answers_the_same_batch_and_an_ended_stream_gives_the_rest() {
        let streams = PageStreams::default();
        let page = open(&streams).await;
        page.send(InvokeResponseBody::Raw(vec![0, 255]))
            .await
            .unwrap();
        page.send(json("7")).await.unwrap();
        let first = streams.read("main", "s", 0).await.unwrap();
        assert_eq!(
            first,
            [
                0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 255, 1, 1, 0, 0, 0, 0, 0, 0, 0, b'7'
            ]
        );
        page.send(json("8")).await.unwrap();
        assert_eq!(streams.read("main", "s", 0).await.unwrap(), first);
        drop(page);
        assert_eq!(
            streams.read("main", "s", 1).await.unwrap(),
            encoded(&[json("8")])
        );
        assert!(streams.read("main", "s", 0).await.is_err());
        assert!(streams.read("main", "s", 2).await.unwrap().is_empty());
        assert!(streams.0.lock().unpoisoned().is_empty());
    }

    #[tokio::test]
    async fn oe14_a_page_that_does_not_read_makes_the_sender_wait() {
        let streams = PageStreams::default();
        let page = open(&streams).await;
        while page.try_send(json("1")).is_ok() {}
        assert_eq!(page.max_capacity(), WAITING_MESSAGES);
        streams.read("main", "s", 0).await.unwrap();
        assert_eq!(page.capacity(), WAITING_MESSAGES);
    }

    #[tokio::test]
    async fn oe14_a_window_that_goes_ends_its_held_read_and_its_sender_only() {
        let streams = PageStreams::default();
        let page = open(&streams).await;
        let other = streams
            .serve("other", "s", |page| async { Ok(page) })
            .await
            .unwrap();
        let (read, ()) = tokio::join!(streams.read("main", "s", 0), async {
            tokio::task::yield_now().await;
            streams.forget("main");
        });
        assert!(read.is_err());
        assert!(page.is_closed());
        assert!(!other.is_closed());
    }

    #[tokio::test]
    async fn oe14_a_command_that_fails_leaves_no_stream() {
        let streams = PageStreams::default();
        let refused = streams
            .serve("main", "s", |_| async {
                Err::<(), _>(RpcError::internal("no"))
            })
            .await;
        assert!(refused.is_err());
        assert!(streams.0.lock().unpoisoned().is_empty());
    }
}
