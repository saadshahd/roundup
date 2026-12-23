use super::*;

impl Run {
    pub(super) async fn restart(&mut self) {
        let socket = self.daemon.socket.clone();
        self.daemon.leave_survivors();
        let _ = self.daemon.child.kill();
        let _ = self.daemon.child.wait();
        let _ = std::fs::remove_file(&socket);
        self.daemon = launch(self.dir.path(), self.data.path());
        self.user = Client::connect(&self.daemon.socket).await.unwrap();
        self.watcher = Client::connect(&self.daemon.socket).await.unwrap();
        self.watcher
            .request("events.subscribe", Value::Null)
            .await
            .unwrap();
        self.sender = Client::connect(&self.daemon.socket).await.unwrap();
        self.sender
            .request(
                "daemon.identify",
                json!({"actor":{"kind":"agent","id":"b50"}}),
            )
            .await
            .unwrap();
        let node = self
            .user
            .request("agent.resume", json!({"id":self.child}))
            .await
            .unwrap();
        self.terminal = node["terminal_id"].clone();
        self.attempt = node["attempt"].clone();
        self.ready().await;
        self.signal(json!({"hook_event_name":"UserPromptSubmit","prompt":"Wait for notes"}))
            .await;
        self.signal(json!({"hook_event_name":"Stop"})).await;
    }
}

#[tokio::test]
async fn b52_a_restart_with_a_sent_note_delivers_it_once() {
    for kind in ["note", "question"] {
        let mut run = Run::start().await;
        run.kind = kind;
        let id = run.note("once").await;
        until_async(BOUND, "taken up", async || {
            (!run.entries().is_empty()).then_some(())
        })
        .await;
        assert_eq!(run.taken(), [format!("rup-{id}")]);
        run.restart().await;
        run.idle_edge().await;
        until_async(BOUND, "taken up again", async || {
            (run.entries() == [format!("rup-{id}")]).then_some(())
        })
        .await;
        run.record(&[id]).await;
        until_async(BOUND, "delivered", async || {
            (run.status(id).await.0 == "delivered").then_some(())
        })
        .await;
        assert_eq!(run.entries(), [format!("rup-{id}")]);
        assert_eq!(
            run.taken(),
            [format!("rup-{id}")],
            "a retry is not another peer uptake"
        );
        assert_eq!(run.typed().await, 0);
        assert_eq!(run.seen().await, [id]);
    }
}
