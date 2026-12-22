use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use crate::conn::Conn;
use crate::error::{Error, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub old: String,
    pub new: String,
}

impl Conn {
    pub async fn file_read(&self, path: &str, cwd: Option<&str>) -> Result<String> {
        let reply = self
            .listed_call("file.read", json!({"path": path, "cwd": cwd}))
            .await?;
        match reply.get("text").and_then(Value::as_str) {
            Some(text) => Ok(text.to_owned()),
            None => Err(Error::Protocol("file.read: no text".into())),
        }
    }

    pub async fn file_write(&self, path: &str, cwd: Option<&str>, bytes: &[u8]) -> Result<u64> {
        let data = STANDARD.encode(bytes);
        let reply = self
            .listed_call(
                "file.write",
                json!({"path": path, "cwd": cwd, "data": data}),
            )
            .await?;
        written(&reply, "file.write")
    }

    pub async fn file_edit(&self, path: &str, cwd: Option<&str>, edits: &[Edit]) -> Result<u64> {
        let edits: Vec<Value> = edits
            .iter()
            .map(|e| json!({"old": e.old, "new": e.new}))
            .collect();
        let reply = self
            .listed_call(
                "file.edit",
                json!({"path": path, "cwd": cwd, "edits": edits}),
            )
            .await?;
        written(&reply, "file.edit")
    }
}

fn written(reply: &Value, method: &str) -> Result<u64> {
    reply
        .get("bytes")
        .and_then(Value::as_u64)
        .ok_or_else(|| Error::Protocol(format!("{method}: no bytes")))
}
