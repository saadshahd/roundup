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

    fn waiting(message: u32) -> Result<Value, RpcError> {
        rpc::reply(&contracts::agent::PromptReply {
            waiting: Some(true),
            message: Some(message),
            text: Some(format!(
                "Agent is working and the text is queued as Message {message}; it is written when the Agent is idle."
            )),
        })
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
            return Self::waiting(first);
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
        Self::waiting(queued.id)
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

    pub(super) async fn hold_typed_prompt(
        &self,
        conn: &Conn,
        params: &Value,
        refused: &RpcError,
    ) -> Result<Value, RpcError> {
        if let (Some(messages), Some(agent), Some(text)) = (
            self.sender.get(),
            params.get("id").and_then(Value::as_str),
            params.get("text").and_then(Value::as_str),
        ) && let Err(err) = messages.hold_typed_prompt(&conn.actor, agent, text).await
        {
            log::warn!("rupd: could not hold the typed prompt for {agent}: {err}");
        }
        Err(refused.clone())
    }
}
