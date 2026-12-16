use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};

const WAIT: Duration = Duration::from_secs(540);

fn flags(args: &[&str]) -> Result<agents::AgyRules, String> {
    let usage = || "usage: rup agy-approve [--door] [--no-mcp] [--dir <path>]...".to_owned();
    let mut rules = agents::AgyRules {
        mcp: true,
        ..Default::default()
    };
    let mut args = args.iter();
    while let Some(&arg) = args.next() {
        match arg {
            "--door" => rules.door = true,
            "--no-mcp" => rules.mcp = false,
            "--dir" => rules
                .dirs
                .push(PathBuf::from(args.next().ok_or_else(usage)?)),
            _ => return Err(usage()),
        }
    }
    Ok(rules)
}

pub async fn run(args: &[&str]) -> Result<(), String> {
    let mut rules = flags(args)?;
    let mut input = String::new();
    std::io::stdin()
        .read_to_string(&mut input)
        .map_err(|err| format!("cannot read the payload: {err}"))?;
    let Ok(payload) = serde_json::from_str::<Value>(&input) else {
        println!("{}", agents::AgySettlement::Allow.answer());
        return Ok(());
    };
    let agent = std::env::var("ROUNDUP_AGENT_ID").unwrap_or_default();
    let context = if agent.is_empty() {
        None
    } else {
        context(&agent).await
    };
    if let Some(order) = context
        .as_ref()
        .and_then(|context| context.this.order.as_ref())
    {
        rules.authority = agents::AgyAuthority::of_order(order);
    }
    let settled = agents::agy_decision(&rules, &payload);
    let door = context
        .as_ref()
        .filter(|context| context.parent.is_some())
        .map(|context| context.ask.to.as_str());
    let answer = match (&settled, door) {
        (agents::AgySettlement::AskDoor(call), Some(door)) => ask(&agent, door, call)
            .await
            .unwrap_or_else(|_| settled.answer()),
        _ => settled.answer(),
    };
    println!("{answer}");
    Ok(())
}

async fn context(agent: &str) -> Option<contracts::agent::Context> {
    let client = super::identified(agent).await.ok()?;
    let value = client
        .request("agent.context", json!({"id": agent}))
        .await
        .ok()?;
    serde_json::from_value(value).ok()
}

async fn ask(agent: &str, door: &str, call: &str) -> Result<Value, String> {
    let mut client = super::identified(agent).await?;
    client
        .request("events.subscribe", Value::Null)
        .await
        .map_err(|err| err.to_string())?;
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
    let asked = sent
        .get("id")
        .and_then(|id| id.as_u64())
        .ok_or("the question has no id")?;
    let waiting = async {
        loop {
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
            if client.next_event().await.is_none() {
                return Err("the Daemon closed the connection".to_owned());
            }
        }
    };
    if let Ok(settled) = tokio::time::timeout(WAIT, waiting).await {
        return settled;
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
