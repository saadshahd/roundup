//! MC30, MC31: a program run to its end where a core is, through the core's own `machine.exec`:
//! its stdout, stderr and exit code, in one reply, so a program that ends before a reader could
//! attach loses nothing.

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use crate::conn::Conn;
use crate::error::{Error, Result};

/// The longest run `machine.exec` allows, in seconds.
const MAX_SECONDS: f64 = 600.0;
/// How long past the run's own limit the reply may take to arrive.
const REPLY_GRACE: Duration = Duration::from_secs(5);

/// How a program run through [`Conn::exec`] ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exec {
    /// `None` when a signal ended the program.
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Conn {
    /// Run `argv` in `cwd` on this core's machine and wait for it to end, for at most `limit`.
    /// A program or folder the core cannot start is the core's own `spawn_failed`; output the core
    /// cut short is an error, never a partial answer.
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
