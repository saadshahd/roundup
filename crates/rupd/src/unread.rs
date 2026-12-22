use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use contracts::Actor;
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

use crate::connection::Frame;

/// EO1b: how long an answer no caller read waits for the same call. A later one is a new call.
pub(crate) const KEPT: Duration = Duration::from_secs(10 * 60);

struct Kept {
    answer: Value,
    at: Instant,
}

impl Kept {
    fn is_fresh(&self) -> bool {
        self.at.elapsed() < KEPT
    }
}

type Slot = Arc<tokio::sync::Mutex<Option<Kept>>>;

/// EO1b: the answers whose callers hung up before reading them. The same call from the same
/// actor gets the kept answer instead of running again, and waits while the first still runs.
#[derive(Default)]
pub(crate) struct Unread(parking_lot::Mutex<HashMap<String, Slot>>);

impl Unread {
    pub(crate) async fn answer(
        &self,
        actor: &Actor,
        request: &Value,
        replies: &mpsc::UnboundedSender<Frame>,
        run: impl Future<Output = Option<Frame>>,
    ) {
        let key = serde_json::json!([actor.kind, actor.id, request["method"], request["params"]])
            .to_string();
        let slot = Arc::clone(self.0.lock().entry(key).or_default());
        {
            let mut unread = slot.lock().await;
            let answer = match unread.take().filter(Kept::is_fresh) {
                Some(kept) => Some(kept.answer),
                None => run.await.and_then(|frame| frame.into_value().ok()),
            };
            if let Some(mut answer) = answer {
                if let Some(reply) = answer.as_object_mut() {
                    reply.insert("id".to_owned(), request["id"].clone());
                }
                let (told, read) = oneshot::channel();
                let sent = replies.send(Frame::Answer(answer.clone(), told)).is_ok();
                let was_read = sent && read.await.is_ok();
                if !was_read && answer.get("result").is_some() {
                    *unread = Some(Kept {
                        answer,
                        at: Instant::now(),
                    });
                }
            }
        }
        drop(slot);
        self.0.lock().retain(|_, slot| {
            Arc::strong_count(slot) > 1
                || slot
                    .try_lock()
                    .is_ok_and(|unread| unread.as_ref().is_some_and(Kept::is_fresh))
        });
    }
}
