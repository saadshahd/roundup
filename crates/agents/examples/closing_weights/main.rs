#![allow(dead_code, clippy::unwrap_used, clippy::indexing_slicing)]

#[path = "../../src/closing/mod.rs"]
mod closing;

use closing::{Verdict, plain_rules, put, rules, weigh};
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
            let read = weigh::last_sentences(text);
            let settled = plain_rules(text).or_else(|| put(&read));
            let sentences: Vec<Value> = read
                .iter()
                .map(|sentence| {
                    json!({
                        "text": sentence.text,
                        "buckets": sentence.buckets().collect::<Vec<_>>(),
                    })
                })
                .collect();
            json!({"id": row["id"], "rules": named(settled), "sentences": sentences})
        };
        writeln!(out, "{read}").unwrap();
    }
}
