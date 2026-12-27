#![allow(dead_code, clippy::unwrap_used, clippy::indexing_slicing)]

#[path = "../../src/closing/mod.rs"]
mod closing;

use closing::{Verdict, plain_rules, rules, weigh};
use serde_json::{Value, json};
use std::io::{BufRead, Write};

fn named(verdict: Option<Verdict>) -> Value {
    match verdict {
        Some(Verdict::Asks(question)) => json!({"asks": question}),
        Some(Verdict::Reports) => json!("reports"),
        Some(Verdict::Unclear) => json!("unclear"),
        None => Value::Null,
    }
}

fn main() {
    let mode = std::env::args().nth(1).unwrap();
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let row: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let text = row["text"].as_str().unwrap();
        let read = if mode == "verdicts" {
            json!({"id": row["id"], "verdict": named(Some(rules(text)))})
        } else {
            let sentences: Vec<Value> = weigh::last_sentences(text)
                .iter()
                .map(|sentence| {
                    json!({
                        "text": sentence.text,
                        "buckets": sentence.buckets().collect::<Vec<_>>(),
                        "asks_from": sentence.asks_from(),
                    })
                })
                .collect();
            json!({"id": row["id"], "rules": named(plain_rules(text)), "sentences": sentences})
        };
        writeln!(out, "{read}").unwrap();
    }
}
