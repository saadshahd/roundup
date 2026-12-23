use std::io::Read;
use std::process::ExitCode;

use serde_json::{Value, json};

use super::{BAD_USAGE, DONE, FAILED, Failure, bad_usage, connect};
use crate::mcp::CALL_TIMEOUT;

pub(super) const EXT_HELP: &str = "\
Find, add, update, key and remove Extensions without a Terminal step beyond this one command.

Usage:
  rup ext list
  rup ext add <npm|git|path> [--yes]
  rup ext update <extension> [--yes]
  rup ext remove <extension>
  rup ext on <extension> [--yes]
  rup ext off <extension>
  rup ext key <extension> <setting> [--stdin]

`add` and `update` fetch to a staging folder and read the manifest only; nothing runs. They print the source, the version and the capabilities asked, and install after you answer y, or at once with `--yes`. An added Extension is off until you turn its switch on in Settings or with rup ext on.
`key` prints `set` or `not set`; with `--stdin` it keeps the value read from standard input in the Keychain, and it is never read back.

Example:
  rup ext add ./my-extension --yes
";

pub(super) fn command(args: &[String]) -> Option<Vec<String>> {
    match args.split_first() {
        Some((ext, rest)) if ext == "ext" => Some(rest.to_vec()),
        _ => None,
    }
}

async fn call(client: &rpc::Client, method: &str, params: Value) -> Result<Value, ExitCode> {
    match tokio::time::timeout(CALL_TIMEOUT, client.request(method, params)).await {
        Ok(Ok(result)) => Ok(result),
        Ok(Err(err)) => {
            eprintln!("rup: {} ({})", err.message, super::code_name(err.code));
            Err(ExitCode::from(FAILED))
        }
        Err(_) => {
            eprintln!(
                "rup: no answer within {} s (UNKNOWN_OUTCOME)",
                CALL_TIMEOUT.as_secs()
            );
            Err(ExitCode::from(FAILED))
        }
    }
}

fn confirmed(staged: &Value, yes: bool) -> bool {
    let shown = |key: &str| {
        staged[key]
            .as_array()
            .map(|list| {
                list.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default()
    };
    println!(
        "{} {} from {}\nasks: {}\nadds: {}",
        staged["name"].as_str().unwrap_or_default(),
        staged["version"].as_str().unwrap_or("(no version)"),
        staged["source"].as_str().unwrap_or_default(),
        shown("uses"),
        shown("added"),
    );
    if yes {
        return true;
    }
    eprint!("Install? [y/N] ");
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer).is_ok() && answer.trim().eq_ignore_ascii_case("y")
}

pub(super) async fn run(args: &[String]) -> ExitCode {
    let yes = args.iter().any(|arg| arg == "--yes");
    let stdin = args.iter().any(|arg| arg == "--stdin");
    let words: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|arg| !matches!(*arg, "--yes" | "--stdin"))
        .collect();
    if args.iter().any(|arg| arg == "-h" || arg == "--help") {
        print!("{EXT_HELP}");
        return ExitCode::from(DONE);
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
    let done = match words.as_slice() {
        ["list"] => call(&client, "extension.list", json!({}))
            .await
            .map(|rows| println!("{rows:#}")),
        ["add", source] => {
            commit(&client, json!({"source": source}), "extension.install", yes).await
        }
        ["update", dir] => commit(&client, json!({"dir": dir}), "extension.update", yes).await,
        ["on", dir] => turn_on(&client, dir, yes).await,
        ["off", dir] => call(&client, "extension.setOn", json!({"dir": dir, "on": false}))
            .await
            .map(|_| println!("off")),
        ["remove", dir] => call(&client, "extension.remove", json!({"dir": dir}))
            .await
            .map(|_| ()),
        ["key", dir, name] if stdin => {
            let mut value = String::new();
            if std::io::stdin().read_to_string(&mut value).is_err() {
                return bad_usage("rup ext key --stdin could not read standard input");
            }
            call(
                &client,
                "extension.setSecret",
                json!({"dir": dir, "name": name, "value": value.trim_end_matches('\n')}),
            )
            .await
            .map(|_| ())
        }
        ["key", dir, name] => call(&client, "extension.settings", json!({"dir": dir}))
            .await
            .map(|page| {
                let shown = page
                    .get("settings")
                    .and_then(|rows| rows.as_array())
                    .into_iter()
                    .flatten()
                    .find(|row| row.pointer("/decl/name").is_some_and(|n| n == *name))
                    .map_or("not set", |row| {
                        row.get("value")
                            .and_then(|v| v.as_str())
                            .unwrap_or("not set")
                    });
                println!("{shown}");
            }),
        _ => {
            eprintln!("rup: see `rup ext --help`");
            return ExitCode::from(BAD_USAGE);
        }
    };
    match done {
        Ok(()) => ExitCode::from(DONE),
        Err(code) => code,
    }
}

async fn commit(
    client: &rpc::Client,
    stage: Value,
    method: &str,
    yes: bool,
) -> Result<(), ExitCode> {
    let staged = call(client, "extension.stage", stage).await?;
    if !confirmed(&staged, yes) {
        eprintln!("rup: not installed");
        return Err(ExitCode::from(FAILED));
    }
    let row = call(client, method, json!({"id": staged.get("id")})).await?;
    println!("{row:#}");
    Ok(())
}

async fn turn_on(client: &rpc::Client, dir: &str, yes: bool) -> Result<(), ExitCode> {
    let listed = call(client, "extension.capabilities", json!({})).await?;
    let found = listed
        .as_array()
        .into_iter()
        .flatten()
        .find(|row| row["dir"] == dir);
    if let Some(row) = found {
        let asked = row["asked"]
            .as_array()
            .map(|list| {
                list.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        println!("{}\nasks: {asked}", row["name"].as_str().unwrap_or(dir));
        if !yes {
            eprint!("Turn on? [y/N] ");
            let mut answer = String::new();
            let said = std::io::stdin().read_line(&mut answer).is_ok()
                && answer.trim().eq_ignore_ascii_case("y");
            if !said {
                eprintln!("rup: not turned on");
                return Err(ExitCode::from(FAILED));
            }
        }
    }
    call(client, "extension.setOn", json!({"dir": dir, "on": true})).await?;
    println!("on");
    Ok(())
}
