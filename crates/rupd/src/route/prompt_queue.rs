use super::*;

impl Daemon {
    pub(super) async fn queue_refused_prompt(
        &self,
        conn: &Conn,
        params: &Value,
        refused: &RpcError,
    ) -> Result<Value, RpcError> {
        if refused.code == code::NOT_FOUND && refused.message.ends_with("is not running") {
            return Err(RpcError::new(
                refused.code,
                format!("{}; leave it a Message with message_send", refused.message),
            ));
        }
        if refused.code != code::BUSY {
            return Err(refused.clone());
        }
        self.queue_prompt(conn, params).await
    }

    fn waiting(message: u32, holder: &str) -> Result<Value, RpcError> {
        rpc::reply(&contracts::agent::PromptReply {
            waiting: Some(true),
            message: Some(message),
            text: Some(format!(
                "Agent is {holder} and the text is queued as Message {message}; it is written when the Agent is idle."
            )),
        })
    }

    async fn status_word(&self, params: &Value) -> String {
        let id = params.get("id").and_then(Value::as_str);
        let status = self.rail().await.ok().and_then(|nodes| {
            nodes
                .into_iter()
                .find(|node| Some(node.id.as_str()) == id)
                .and_then(|node| node.status().cloned())
        });
        match status {
            Some(status)
                if status.kind == contracts::Kind::Working && status.label == "starting" =>
            {
                "starting".to_owned()
            }
            Some(status) => serde_json::to_value(status.kind)
                .ok()
                .and_then(|word| word.as_str().map(str::to_owned))
                .unwrap_or_else(|| "working".to_owned()),
            None => "working".to_owned(),
        }
    }

    async fn pending_prompt(&self, conn: &Conn, params: &Value) -> Result<Option<u32>, RpcError> {
        let pending = self
            .reader()
            .call::<Vec<contracts::message::Message>>(
                "message",
                "message.list",
                serde_json::json!({"to": params.get("id"), "status": "pending"}),
                conn.actor.clone(),
            )
            .await?;
        let text = params.get("text").and_then(Value::as_str);
        let to = params.get("id").and_then(Value::as_str);
        Ok(pending
            .iter()
            .find(|m| {
                m.from.id == conn.actor.id
                    && Some(m.to.as_str()) == to
                    && Some(m.body.as_str()) == text
            })
            .map(|m| m.id))
    }

    pub(super) async fn queue_prompt(
        &self,
        conn: &Conn,
        params: &Value,
    ) -> Result<Value, RpcError> {
        if let Some(first) = self.pending_prompt(conn, params).await? {
            return Self::waiting(first, &self.status_word(params).await);
        }
        let queued = self
            .reader()
            .call::<contracts::message::Message>(
                "message",
                "message.send",
                serde_json::json!({
                    "to": params.get("id"),
                    "kind": "note",
                    "body": params.get("text"),
                }),
                conn.actor.clone(),
            )
            .await?;
        Self::waiting(queued.id, &self.status_word(params).await)
    }

    pub(super) fn typed_waiting(message: u32) -> Result<Value, RpcError> {
        rpc::reply(&contracts::agent::PromptReply {
            waiting: Some(true),
            message: Some(message),
            text: Some(format!(
                "The same text was typed and no receipt arrived; Message {message} holds it and nothing was written again. Read the Agent's Terminal before sending anything else."
            )),
        })
    }

    fn typed_before(message: u32) -> Result<Value, RpcError> {
        rpc::reply(&contracts::agent::PromptReply {
            message: Some(message),
            text: Some(format!(
                "The same text was typed just before rupd restarted; Message {message} holds it and nothing was written again."
            )),
            ..Default::default()
        })
    }

    pub(super) async fn unreceipted_prompt(
        &self,
        conn: &Conn,
        params: &Value,
    ) -> Result<Option<u32>, RpcError> {
        let (Some(messages), Some(agent)) =
            (self.sender.get(), params.get("id").and_then(Value::as_str))
        else {
            return Ok(None);
        };
        Ok(self
            .pending_prompt(conn, params)
            .await?
            .filter(|first| messages.awaits_typed_receipt(agent, *first)))
    }

    fn typed_prompt<'a>(
        &self,
        params: &'a Value,
    ) -> Option<(&Arc<messages::Messages>, &'a str, &'a str)> {
        Some((
            self.sender.get()?,
            params.get("id")?.as_str()?,
            params.get("text")?.as_str()?,
        ))
    }

    pub(super) async fn record_typed_prompt(
        &self,
        conn: &Conn,
        params: &Value,
    ) -> Result<(), RpcError> {
        let Some((messages, agent, text)) = self.typed_prompt(params) else {
            return Ok(());
        };
        messages
            .record_typed_prompt(&conn.actor, agent, text)
            .await
            .map_err(|err| RpcError::internal(format!("nothing was typed: {err}")))
    }

    pub(super) async fn take_typed_prompt(&self, params: &Value) {
        if let Some((messages, agent, text)) = self.typed_prompt(params) {
            messages.confirm_submitted(agent, text).await;
        }
    }

    pub(crate) fn answer_typed_prompt(&self, from: &contracts::Actor, params: &Value) {
        if let Some((messages, agent, text)) = self.typed_prompt(params) {
            messages.answer_typed_prompt(from, agent, text);
        }
    }

    pub(super) fn forget_typed_prompt(&self, from: &contracts::Actor, params: &Value) {
        if let Some((messages, agent, text)) = self.typed_prompt(params) {
            messages.forget_typed_prompt(from, agent, text);
        }
    }

    pub(super) async fn hold_typed_prompt(
        &self,
        conn: &Conn,
        params: &Value,
        refused: &RpcError,
    ) -> Result<Value, RpcError> {
        if let Some((messages, agent, text)) = self.typed_prompt(params)
            && let Err(err) = messages.hold_typed_prompt(&conn.actor, agent, text).await
        {
            log::warn!("rupd: could not hold the typed prompt for {agent}: {err}");
        }
        Err(refused.clone())
    }

    pub(super) async fn resent_after_restart(
        &self,
        conn: &Conn,
        after: After,
        params: &Value,
    ) -> Result<Option<Result<Value, RpcError>>, RpcError> {
        let prompt = after == After::PromptQueue;
        if !prompt && after != After::MessageSend {
            return Ok(None);
        }
        let Some(messages) = self.sender.get() else {
            return Ok(None);
        };
        if prompt
            && let Some((messages, agent, text)) = self.typed_prompt(params)
            && let Some(first) = messages
                .recovered_prompt(&conn.actor, agent, text)
                .map_err(|err| RpcError::internal(err.to_string()))?
        {
            return Ok(Some(
                if first.status == contracts::message::MessageStatus::Pending {
                    Self::typed_waiting(first.id)
                } else {
                    Self::typed_before(first.id)
                },
            ));
        }
        let window = crate::unread::KEPT.as_millis() as i64;
        let now = provenance::now_ms();
        let (to, body) = if prompt {
            (params.get("id"), params.get("text"))
        } else {
            (params.get("to"), params.get("body"))
        };
        let kind = if prompt {
            "note"
        } else {
            params.get("kind").and_then(Value::as_str).unwrap_or("note")
        };
        let reply_to = params.get("replyTo").and_then(Value::as_u64);
        let first = messages
            .pending()
            .map_err(|err| RpcError::internal(err.to_string()))?
            .into_iter()
            .find(|m| {
                m.status == contracts::message::MessageStatus::Pending
                    && m.at < self.started_ms
                    && now - m.at < window
                    && m.from.kind == conn.actor.kind
                    && m.from.id == conn.actor.id
                    && Some(m.to.as_str()) == to.and_then(Value::as_str)
                    && Some(m.body.as_str()) == body.and_then(Value::as_str)
                    && m.reply_to.map(u64::from) == reply_to
                    && serde_json::to_value(m.kind).is_ok_and(|saved| saved == kind)
            });
        if let Some(first) = first {
            return Ok(Some(if prompt {
                Self::waiting(first.id, &self.status_word(params).await)
            } else {
                rpc::reply(&first)
            }));
        }
        if prompt && now - self.started_ms < window {
            log::warn!("rupd: typed text may repeat: first call unsaved");
        }
        Ok(None)
    }
}
