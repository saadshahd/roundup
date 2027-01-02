use std::io::Read;
use std::path::Path;
use std::time::Duration;

use contracts::message::{StopHandover, StopHandoverParams, TranscriptEnd};
use serde_json::{Value, json};

const DEADLINE: Duration = Duration::from_secs(2);

pub async fn run(agent_id: &str) {
    let params = match params(agent_id) {
        Ok(params) => params,
        Err(why) => return println!("{}", fallback(&why)),
    };
    let answer = match rpc::socket_path() {
        Ok(socket) => answer(&socket, params.clone(), DEADLINE).await,
        Err(err) => Err(err.to_string()),
    };
    println!(
        "{}",
        answer.unwrap_or_else(|why| {
            give_up(agent_id, params);
            fallback(&why)
        })
    );
}

fn give_up(agent_id: &str, params: StopHandoverParams) {
    let params = StopHandoverParams {
        gave_up: true,
        ..params
    };
    if let Err(err) = crate::machine::spool(agent_id, "message.stopHandover", |_| json!(params)) {
        eprintln!("rup: cannot spool that no hand-over was printed: {err}");
    }
}

fn params(agent_id: &str) -> Result<StopHandoverParams, String> {
    let asked_at = time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000;
    let asked_at = i64::try_from(asked_at).map_err(|err| err.to_string())?;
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
    let transcript = ["transcript_path", "transcriptPath"]
        .into_iter()
        .find_map(|key| payload.get(key)?.as_str())
        .and_then(|path| {
            let bytes = i64::try_from(std::fs::metadata(path).ok()?.len()).ok()?;
            let path = path.to_owned();
            Some(TranscriptEnd { path, bytes })
        });
    Ok(StopHandoverParams {
        id: agent_id.to_owned(),
        attempt,
        payload: agents::stop_fields(&payload),
        asked_at,
        gave_up: false,
        transcript,
    })
}

fn fallback(why: &str) -> Value {
    eprintln!("rup: no hand-over: {why}");
    json!({})
}

async fn answer(
    socket: &Path,
    params: StopHandoverParams,
    within: Duration,
) -> Result<Value, String> {
    match tokio::time::timeout(within, ask(socket, params)).await {
        Ok(Ok(answer)) if answer.is_object() => Ok(answer),
        Ok(Ok(other)) => Err(format!("the answer is not an object: {other}")),
        Ok(Err(why)) => Err(why),
        Err(_) => Err(format!(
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
            asked_at: 0,
            gave_up: false,
            transcript: None,
        }
    }

    #[tokio::test]
    async fn ch6_no_daemon_or_a_silent_one_is_an_error_in_time() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("rpc.sock");
        assert!(answer(&socket, stop(), DEADLINE).await.is_err());

        let _listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        let started = std::time::Instant::now();
        let within = Duration::from_millis(200);
        assert!(answer(&socket, stop(), within).await.is_err());
        assert!(started.elapsed() >= within && started.elapsed() < within * 5);
    }
}
