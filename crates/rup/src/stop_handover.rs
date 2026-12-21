use std::io::Read;
use std::path::Path;
use std::time::Duration;

use contracts::message::{StopHandover, StopHandoverParams};
use serde_json::{Value, json};

const DEADLINE: Duration = Duration::from_secs(2);

pub async fn run(agent_id: &str) {
    let answer = match (params(agent_id), rpc::socket_path()) {
        (Ok(params), Ok(socket)) => answer(&socket, params, DEADLINE).await,
        (Err(why), _) => fallback(&why),
        (_, Err(err)) => fallback(&err.to_string()),
    };
    println!("{answer}");
}

fn params(agent_id: &str) -> Result<StopHandoverParams, String> {
    let attempt = std::env::var("ROUNDUP_ATTEMPT")
        .ok()
        .and_then(|attempt| contracts::agent::Ordinal::parse(&attempt))
        .ok_or("ROUNDUP_ATTEMPT is missing or malformed")?;
    let mut input = String::new();
    std::io::stdin()
        .read_to_string(&mut input)
        .map_err(|err| format!("cannot read the payload: {err}"))?;
    let payload: Value =
        serde_json::from_str(&input).map_err(|err| format!("the payload is not JSON: {err}"))?;
    Ok(StopHandoverParams {
        id: agent_id.to_owned(),
        attempt,
        payload: agents::stop_fields(&payload),
    })
}

fn fallback(why: &str) -> Value {
    eprintln!("rup: no hand-over: {why}");
    json!({})
}

async fn answer(socket: &Path, params: StopHandoverParams, within: Duration) -> Value {
    match tokio::time::timeout(within, ask(socket, params)).await {
        Ok(Ok(answer)) if answer.is_object() => answer,
        Ok(Ok(other)) => fallback(&format!("the answer is not an object: {other}")),
        Ok(Err(why)) => fallback(&why),
        Err(_) => fallback(&format!(
            "the Daemon did not answer within {} ms",
            within.as_millis()
        )),
    }
}

async fn ask(socket: &Path, params: StopHandoverParams) -> Result<Value, String> {
    let client = super::identified_at(socket, &params.id).await?;
    let reply = client
        .request("message.stopHandover", params)
        .await
        .map_err(super::hung_up)?;
    serde_json::from_value::<StopHandover>(reply)
        .map(|reply| reply.answer)
        .map_err(|err| format!("the reply is unreadable: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stop() -> StopHandoverParams {
        StopHandoverParams {
            id: "7".into(),
            attempt: contracts::agent::Ordinal::first(),
            payload: json!({"hook_event_name": "Stop", "turn_id": "t", "stop_hook_active": false}),
        }
    }

    #[tokio::test]
    async fn ch6_no_daemon_or_a_silent_one_prints_empty_in_time() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("rpc.sock");
        assert_eq!(answer(&socket, stop(), DEADLINE).await, json!({}));

        let _listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        let started = std::time::Instant::now();
        let within = Duration::from_millis(200);
        assert_eq!(answer(&socket, stop(), within).await, json!({}));
        assert!(started.elapsed() >= within && started.elapsed() < within * 5);
    }
}
