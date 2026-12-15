use std::io::Read;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const WAIT: Duration = Duration::from_secs(540);
const POLL: Duration = Duration::from_secs(1);

#[derive(Default)]
struct Flags {
    rules: agents::AgyRules,
    ask: Option<(String, String)>,
}

fn flags(args: &[&str]) -> Result<Flags, String> {
    let usage = || {
        "usage: rup agy-approve [--door] [--no-mcp] [--may <list>] [--dir <path>]... [--ask <agent> <door>]"
            .to_owned()
    };
    let mut found = Flags::default();
    found.rules.mcp = true;
    let mut args = args.iter();
    while let Some(&arg) = args.next() {
        match arg {
            "--door" => found.rules.door = true,
            "--no-mcp" => found.rules.mcp = false,
            "--may" => {
                let list = args.next().ok_or_else(usage)?;
                found.rules.authority = agents::AgyAuthority::from_flags(list);
            }
            "--dir" => found
                .rules
                .dirs
                .push(PathBuf::from(args.next().ok_or_else(usage)?)),
            "--ask" => {
                let agent = args.next().ok_or_else(usage)?;
                let door = args.next().ok_or_else(usage)?;
                found.ask = Some(((*agent).to_owned(), (*door).to_owned()));
            }
            _ => return Err(usage()),
        }
    }
    Ok(found)
}

pub async fn run(args: &[&str]) -> Result<(), String> {
    let found = flags(args)?;
    let mut input = String::new();
    std::io::stdin()
        .read_to_string(&mut input)
        .map_err(|err| format!("cannot read the payload: {err}"))?;
    let Ok(payload) = serde_json::from_str::<Value>(&input) else {
        println!("{}", agents::AgySettlement::Allow.answer());
        return Ok(());
    };
    let settled = agents::agy_decision(&found.rules, &payload);
    let answer = match (&settled, &found.ask) {
        (agents::AgySettlement::AskDoor(call), Some((agent, door))) => ask(agent, door, call)
            .await
            .unwrap_or_else(|_| settled.answer()),
        _ => settled.answer(),
    };
    println!("{answer}");
    Ok(())
}

async fn ask(agent: &str, door: &str, call: &str) -> Result<Value, String> {
    let client = super::identified(agent).await?;
    let body = format!(
        "agy asks to run `{call}`, which its Order does not authorize. Answer `approve` to let it run, or `refuse: <reason>`."
    );
    let sent = client
        .request(
            "message.send",
            json!({"to": door, "kind": "question", "body": body}),
        )
        .await
        .map_err(|err| err.to_string())?;
    let asked = sent["id"].as_u64().ok_or("the question has no id")?;
    let started = Instant::now();
    while started.elapsed() < WAIT {
        tokio::time::sleep(POLL).await;
        let listed = client
            .request("message.list", json!({"to": agent}))
            .await
            .map_err(|err| err.to_string())?;
        let reply = listed
            .as_array()
            .into_iter()
            .flatten()
            .find(|message| message["replyTo"].as_u64() == Some(asked));
        if let Some(reply) = reply {
            return Ok(verdict(reply["body"].as_str().unwrap_or_default()));
        }
    }
    Err("the Door did not answer".to_owned())
}

fn verdict(reply: &str) -> Value {
    let text = reply.trim();
    let lower = text.to_lowercase();
    if lower.starts_with("approve") || lower.starts_with("yes") {
        return agents::AgySettlement::Approve.answer();
    }
    let reason = text
        .split_once(':')
        .map_or(text, |(_, reason)| reason.trim());
    agents::agy_deny(if reason.is_empty() {
        "the Door refused"
    } else {
        reason
    })
}
