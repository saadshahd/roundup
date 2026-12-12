//! ISE8838d: a Message to a Job the Daemon ended for idleness resumes it first.

use contracts::{Actor, Kind};
use serde_json::json;

use super::*;
use super::{agent_node, edit};

struct Owner {
    nodes: Vec<RailNode>,
    resumes: StdMutex<Vec<Value>>,
    resume_fails: bool,
}

#[async_trait]
impl Module for Owner {
    fn namespaces(&self) -> &'static [&'static str] {
        &["agent", "rail"]
    }

    async fn call(&self, _ctx: &Ctx, method: &str, params: Value) -> Result<Value, RpcError> {
        match method {
            "rail.tree" => Ok(serde_json::to_value(&self.nodes).unwrap()),
            "agent.resume" => {
                self.resumes.lock().unwrap().push(params);
                if self.resume_fails {
                    Err(RpcError::conflict("no resume"))
                } else {
                    Ok(Value::Null)
                }
            }
            _ => Err(RpcError::method_not_found(method)),
        }
    }
}

fn ended_job(label: &str) -> RailNode {
    edit(agent_node("job", Kind::Done), |door| {
        door.can_resume = true;
        door.terminal_id = None;
        if let Some(status) = door.status.as_mut() {
            status.label = label.into();
        }
    })
}

async fn send_to(job: RailNode, resume_fails: bool) -> (Arc<Owner>, Value) {
    let dir = tempfile::tempdir().unwrap();
    let owner = Arc::new(Owner {
        nodes: vec![job],
        resumes: StdMutex::new(Vec::new()),
        resume_fails,
    });
    let bus = Bus::new();
    let agents: Arc<dyn Module> = owner.clone();
    let messages = Messages::open(dir.path(), bus.clone(), agents).unwrap();
    let ctx = Ctx {
        actor: Actor::user(),
        bus,
        touches: Arc::new(Touches::in_memory().unwrap()),
    };
    let mut completed = messages.inner.completed.subscribe();
    while completed.recv().await.unwrap() != "initial" {}
    let sent = messages
        .call(
            &ctx,
            "message.send",
            json!({"to":"job","kind":"note","body":"next"}),
        )
        .await
        .unwrap();
    (owner, sent)
}

#[tokio::test]
async fn ise8838d_a_message_to_an_ended_job_resumes_then_delivers() {
    let (owner, sent) = send_to(ended_job(contracts::agent::IDLE_END_LABEL), false).await;
    assert_eq!(*owner.resumes.lock().unwrap(), vec![json!({"id":"job"})]);
    assert_eq!(sent["status"], "pending");
}

#[tokio::test]
async fn ise8838d_a_failed_resume_leaves_the_message_pending() {
    let (owner, sent) = send_to(ended_job(contracts::agent::IDLE_END_LABEL), true).await;
    assert_eq!(owner.resumes.lock().unwrap().len(), 1);
    assert_eq!(sent["status"], "pending");
}

#[tokio::test]
async fn ise8838d_a_stopped_job_is_not_resumed_by_a_message() {
    let (owner, sent) = send_to(ended_job("exited by signal: stopped by you"), false).await;
    assert!(owner.resumes.lock().unwrap().is_empty());
    assert_eq!(sent["status"], "pending");
}

#[tokio::test(start_paused = true)]
async fn b9724_a_send_answers_before_the_receivers_resume_finishes() {
    struct Slow(StdMutex<u32>, RailNode);
    #[async_trait]
    impl Module for Slow {
        fn namespaces(&self) -> &'static [&'static str] {
            &["agent", "rail"]
        }
        async fn call(&self, _: &Ctx, method: &str, _: Value) -> Result<Value, RpcError> {
            match method {
                "rail.tree" => Ok(serde_json::to_value(vec![self.1.clone()]).unwrap()),
                "agent.resume" => {
                    tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                    *self.0.lock().unwrap() += 1;
                    Ok(Value::Null)
                }
                _ => Err(RpcError::method_not_found(method)),
            }
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let slow = Arc::new(Slow(
        StdMutex::new(0),
        ended_job(contracts::agent::IDLE_END_LABEL),
    ));
    let bus = Bus::new();
    let agents: Arc<dyn Module> = slow.clone();
    let messages = Messages::open(dir.path(), bus.clone(), agents).unwrap();
    let ctx = Ctx {
        actor: Actor::user(),
        bus,
        touches: Arc::new(Touches::in_memory().unwrap()),
    };
    let mut completed = messages.inner.completed.subscribe();
    while completed.recv().await.unwrap() != "initial" {}
    let started = tokio::time::Instant::now();
    let sent = messages
        .call(
            &ctx,
            "message.send",
            json!({"to":"job","kind":"note","body":"report"}),
        )
        .await
        .unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
    assert_eq!(sent["status"], "pending");
    assert_eq!(*slow.0.lock().unwrap(), 0);
    tokio::time::sleep(std::time::Duration::from_secs(40)).await;
    assert_eq!(*slow.0.lock().unwrap(), 1);
}

#[tokio::test(start_paused = true)]
async fn b9724_a_send_answers_before_a_slow_nudge_finishes() {
    struct SlowNudge(StdMutex<bool>, RailNode);
    #[async_trait]
    impl Module for SlowNudge {
        fn namespaces(&self) -> &'static [&'static str] {
            &["agent", "rail"]
        }
        async fn call(&self, _: &Ctx, method: &str, _: Value) -> Result<Value, RpcError> {
            match method {
                "rail.tree" => {
                    if *self.0.lock().unwrap() {
                        tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                    }
                    Ok(serde_json::to_value(vec![self.1.clone()]).unwrap())
                }
                "agent.resume" => {
                    *self.0.lock().unwrap() = true;
                    Ok(Value::Null)
                }
                _ => Err(RpcError::method_not_found(method)),
            }
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let agents = Arc::new(SlowNudge(
        StdMutex::new(false),
        ended_job(contracts::agent::IDLE_END_LABEL),
    ));
    let bus = Bus::new();
    let dynamic: Arc<dyn Module> = agents.clone();
    let messages = Messages::open(dir.path(), bus.clone(), dynamic).unwrap();
    let ctx = Ctx {
        actor: Actor::user(),
        bus,
        touches: Arc::new(Touches::in_memory().unwrap()),
    };
    let mut completed = messages.inner.completed.subscribe();
    while completed.recv().await.unwrap() != "initial" {}
    let started = tokio::time::Instant::now();
    let sent = messages
        .call(
            &ctx,
            "message.send",
            json!({"to":"job","kind":"note","body":"report"}),
        )
        .await
        .unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
    assert_eq!(sent["status"], "pending");
    assert_eq!(sent["body"], "report");
}

#[tokio::test(start_paused = true)]
async fn b9752_a_sender_that_hangs_up_does_not_cancel_the_resume() {
    struct Slow(StdMutex<u32>, RailNode);
    #[async_trait]
    impl Module for Slow {
        fn namespaces(&self) -> &'static [&'static str] {
            &["agent", "rail"]
        }
        async fn call(&self, _: &Ctx, method: &str, _: Value) -> Result<Value, RpcError> {
            match method {
                "rail.tree" => Ok(serde_json::to_value(vec![self.1.clone()]).unwrap()),
                "agent.resume" => {
                    tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                    *self.0.lock().unwrap() += 1;
                    Ok(Value::Null)
                }
                _ => Err(RpcError::method_not_found(method)),
            }
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let slow = Arc::new(Slow(
        StdMutex::new(0),
        ended_job(contracts::agent::IDLE_END_LABEL),
    ));
    let bus = Bus::new();
    let agents: Arc<dyn Module> = slow.clone();
    let messages = Messages::open(dir.path(), bus.clone(), agents).unwrap();
    let ctx = Ctx {
        actor: Actor::user(),
        bus,
        touches: Arc::new(Touches::in_memory().unwrap()),
    };
    let mut completed = messages.inner.completed.subscribe();
    while completed.recv().await.unwrap() != "initial" {}
    let send = messages.call(
        &ctx,
        "message.send",
        json!({"to":"job","kind":"note","body":"report"}),
    );
    assert!(
        tokio::time::timeout(std::time::Duration::from_secs(1), send)
            .await
            .is_err()
    );
    tokio::time::sleep(std::time::Duration::from_secs(40)).await;
    assert_eq!(*slow.0.lock().unwrap(), 1);
}
