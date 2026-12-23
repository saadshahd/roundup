use std::process::ExitCode;

use clap::ArgMatches;
use serde_json::Value;

use super::{CALL_TIMEOUT, DONE, FAILED, Failure, Spec, bad_usage, bool_flag, fail, gone};

pub(super) async fn run(spec: &Spec, leaf: &ArgMatches) -> ExitCode {
    use std::io::Write;

    let after = match leaf
        .get_one::<i64>("after")
        .copied()
        .map(u64::try_from)
        .transpose()
    {
        Ok(after) => after,
        Err(_) => return bad_usage("--after takes an Event number, 0 or more"),
    };
    let follow = bool_flag(leaf, "follow");
    let kept = bool_flag(leaf, "kept");
    let names = leaf
        .get_many::<String>("names")
        .map(|names| names.cloned().collect::<Vec<_>>());
    let subscribe = async {
        let socket = rpc::socket_path().map_err(|err| Failure::Gone(err.to_string()))?;
        let shown = socket.display().to_string();
        let client = rpc::Client::connect(&socket)
            .await
            .map_err(|err| gone(&shown, err))?;
        let answer = client
            .request(
                spec.offered.method,
                contracts::SubscribeParams {
                    after,
                    kept,
                    names: names.clone().filter(|_| follow),
                },
            )
            .await
            .map_err(Failure::Rpc)?;
        Ok::<_, Failure>((client, answer))
    };
    let subscribed = tokio::time::timeout(CALL_TIMEOUT, subscribe)
        .await
        .unwrap_or_else(|_| {
            Err(Failure::Gone(format!(
                "no answer within {} s",
                CALL_TIMEOUT.as_secs()
            )))
        });
    let (mut client, answer) = match subscribed {
        Ok(subscribed) => subscribed,
        Err(failure) => return fail(spec, &failure),
    };
    let head = answer
        .get("head")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let mut last = after.or(kept.then_some(0));
    if !follow && last.is_none_or(|last| last >= head) {
        return ExitCode::from(DONE);
    }
    let mut out = std::io::stdout().lock();
    while let Some(event) = client.next_event().await {
        let Some(seq) = event.seq else { continue };
        let listed = names.as_ref().is_none_or(|names| {
            serde_json::to_value(&event).is_ok_and(|json| {
                json.get("name")
                    .and_then(Value::as_str)
                    .is_some_and(|name| names.iter().any(|listed| listed == name))
            })
        });
        let written = if listed {
            serde_json::to_string(&event)
                .map_err(std::io::Error::other)
                .and_then(|json| writeln!(out, "{json}"))
                .and_then(|()| out.flush())
        } else {
            Ok(())
        };
        match written {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::BrokenPipe => {
                return ExitCode::from(DONE);
            }
            Err(err) => {
                return super::unreadable(&format!("cannot write to stdout: {err}"));
            }
        }
        last = Some(seq);
        if !follow && seq >= head {
            return ExitCode::from(DONE);
        }
    }
    let at = last.unwrap_or(head);
    let message = format!("connection lost after event {at}");
    let hint = format!("resume with --after {at}");
    super::report(
        &format!("rup: {message}; {hint}"),
        "UNAVAILABLE",
        &message,
        &hint,
    );
    ExitCode::from(FAILED)
}
