use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use crate::conn::Conn;
use crate::error::{Error, Result};

const MAX_SECONDS: f64 = 600.0;
const REPLY_GRACE: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exec {
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Conn {
    pub async fn exec(&self, argv: &[String], cwd: &str, limit: Duration) -> Result<Exec> {
        let seconds = limit.as_secs_f64().min(MAX_SECONDS);
        let call = self.listed_call(
            "machine.exec",
            json!({"argv": argv, "cwd": cwd, "timeout": seconds}),
        );
        let reply = tokio::time::timeout(limit + REPLY_GRACE, call)
            .await
            .map_err(|_| Error::TimedOut)??;
        if reply.get("timed_out").and_then(Value::as_bool) == Some(true) {
            return Err(Error::TimedOut);
        }
        if reply.get("truncated").and_then(Value::as_bool) == Some(true) {
            return Err(Error::Protocol("machine.exec: output cut short".into()));
        }
        Ok(Exec {
            code: reply
                .get("code")
                .and_then(Value::as_i64)
                .and_then(|c| i32::try_from(c).ok()),
            stdout: decoded(&reply, "stdout")?,
            stderr: decoded(&reply, "stderr")?,
        })
    }
}

fn decoded(reply: &Value, field: &str) -> Result<Vec<u8>> {
    let text = reply
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| Error::Protocol(format!("machine.exec: no {field}")))?;
    STANDARD
        .decode(text)
        .map_err(|err| Error::Protocol(format!("machine.exec: {field}: {err}")))
}
