use std::process::ExitCode;

use serde_json::json;

use super::{DONE, FAILED, Failure, bad_usage, connect};
use crate::mcp::CALL_TIMEOUT;

pub(super) const MODELS_HELP: &str = "\
List the engines this Daemon can start, each with its models and efforts: the ids `rup agent spawn --engine` and `--model` take.

Usage: rup models list [--json]

Example:
  rup models list
";

pub(super) fn command(args: &[String]) -> Option<Vec<String>> {
    match args {
        [models, list, rest @ ..] if models == "models" && list == "list" => Some(rest.to_vec()),
        _ => None,
    }
}

pub(super) async fn run(args: &[String]) -> ExitCode {
    let mut compact = false;
    for arg in args {
        match arg.as_str() {
            "--json" => compact = true,
            "-h" | "--help" => {
                print!("{MODELS_HELP}");
                return ExitCode::from(DONE);
            }
            other => return bad_usage(&format!("rup models list takes no argument {other:?}")),
        }
    }
    let client = match connect(&contracts::Actor::user()).await {
        Ok(client) => client,
        Err(Failure::Gone(why) | Failure::Usage(why)) => {
            eprintln!("rup: {why}");
            return ExitCode::from(FAILED);
        }
        Err(Failure::Rpc(err)) => {
            eprintln!("rup: {}", err.message);
            return ExitCode::from(FAILED);
        }
    };
    match tokio::time::timeout(CALL_TIMEOUT, client.request("models.list", json!({}))).await {
        Ok(Ok(result)) => {
            if compact {
                println!("{result}");
            } else {
                println!("{result:#}");
            }
            ExitCode::from(DONE)
        }
        Ok(Err(err)) => {
            eprintln!("rup: {} ({})", err.message, super::code_name(err.code));
            ExitCode::from(FAILED)
        }
        Err(_) => {
            eprintln!(
                "rup: no answer within {} s (UNKNOWN_OUTCOME)",
                CALL_TIMEOUT.as_secs()
            );
            ExitCode::from(FAILED)
        }
    }
}
