use std::io::Read;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use clap::ArgMatches;
use rmcp::model::JsonObject;
use serde_json::{Map, Value};

use super::Spec;
use super::schema::{Kind, bool_flag};

/// A usage failure while turning the parsed command into a call.
pub(super) struct Usage(pub(super) String);

pub(super) struct Input {
    pub(super) read: bool,
}

impl Input {
    /// I6: `-` is the whole of stdin, as UTF-8.
    fn stdin(&mut self) -> Result<String, Usage> {
        if std::mem::replace(&mut self.read, true) {
            return Err(Usage(
                "stdin is read once; only one argument may be `-`".into(),
            ));
        }
        let mut bytes = Vec::new();
        std::io::stdin()
            .read_to_end(&mut bytes)
            .map_err(|err| Usage(format!("cannot read stdin: {err}")))?;
        String::from_utf8(bytes).map_err(|_| Usage("stdin is not UTF-8 text".into()))
    }

    pub(super) fn text(&mut self, raw: &str) -> Result<String, Usage> {
        if raw == "-" {
            self.stdin()
        } else {
            Ok(raw.to_owned())
        }
    }
}

fn bare_name(raw: &str) -> bool {
    !raw.starts_with(['{', '[', '"', '@']) && !matches!(raw, "null" | "-")
}

fn value_of(
    kind: &Kind,
    name: &str,
    matches: &ArgMatches,
    input: &mut Input,
) -> Result<Option<Value>, Usage> {
    let json = |raw: &str| {
        serde_json::from_str::<Value>(raw)
            .map_err(|err| Usage(format!("--{name} is not JSON: {err}")))
    };
    Ok(match kind {
        Kind::Text(_) => match matches.get_one::<String>(name) {
            Some(raw) => Some(Value::String(input.text(raw)?)),
            None => None,
        },
        Kind::Int => matches.get_one::<i64>(name).map(|n| Value::from(*n)),
        Kind::Number => matches.get_one::<f64>(name).map(|n| Value::from(*n)),
        Kind::Bool => matches.get_one::<bool>(name).map(|on| Value::Bool(*on)),
        Kind::Json => match matches.get_one::<String>(name) {
            // ST1: `@file` names a file that holds the JSON.
            Some(raw) => match raw.strip_prefix('@') {
                Some(file) => {
                    Some(json(&std::fs::read_to_string(file).map_err(|err| {
                        Usage(format!("--{name} cannot read {file}: {err}"))
                    })?)?)
                }
                None if matches!(name, "owner" | "state") && bare_name(raw) => {
                    Some(Value::String(raw.clone()))
                }
                None => Some(json(&input.text(raw)?)?),
            },
            None => None,
        },
        Kind::Array(item) => {
            let values: Vec<Value> = match &**item {
                Kind::Int => matches
                    .get_many::<i64>(name)
                    .map(|many| many.map(|n| Value::from(*n)).collect())
                    .unwrap_or_default(),
                Kind::Number => matches
                    .get_many::<f64>(name)
                    .map(|many| many.map(|n| Value::from(*n)).collect())
                    .unwrap_or_default(),
                Kind::Text(_) => matches
                    .get_many::<String>(name)
                    .map(|many| many.map(|s| Value::String(s.clone())).collect())
                    .unwrap_or_default(),
                _ => matches
                    .get_many::<String>(name)
                    .map(|many| many.map(|raw| json(raw)).collect::<Result<_, _>>())
                    .transpose()?
                    .unwrap_or_default(),
            };
            (!values.is_empty()).then_some(Value::Array(values))
        }
    })
}

pub(super) fn arguments(spec: &Spec, leaf: &ArgMatches) -> Result<JsonObject, Usage> {
    let mut input = Input { read: false };
    let mut out = Map::new();
    if spec.offered.method == "terminal.write" {
        let enter = !bool_flag(leaf, "no-enter");
        let data = match (
            leaf.get_one::<String>("base64"),
            leaf.get_one::<String>("text"),
        ) {
            (Some(_), Some(_)) => {
                return Err(Usage("pass the text or --base64, not both".into()));
            }
            (Some(_), None) if !enter => {
                return Err(Usage(
                    "--base64 sends raw bytes, so it conflicts with --no-enter".into(),
                ));
            }
            (Some(raw), None) => raw.clone(),
            (None, Some(raw)) => {
                let mut bytes = input.text(raw)?.into_bytes();
                if enter {
                    bytes.push(b'\r');
                }
                STANDARD.encode(bytes)
            }
            (None, None) => return Err(Usage("give the text to type, or --base64 <data>".into())),
        };
        out.insert("data".into(), Value::String(data));
    }
    for field in &spec.fields {
        if spec.offered.method == "terminal.write"
            && matches!(field.name.as_str(), "text" | "no-enter" | "base64")
        {
            continue;
        }
        if spec.offered.method == "todo.assign" && field.name == "owner-ref" {
            if let Some(agent) = leaf.get_one::<String>("owner-ref") {
                if leaf.get_one::<String>("owner").is_some() {
                    return Err(Usage("pass the owner once: positional or --owner".into()));
                }
                out.insert("owner".into(), Value::String(agent.clone()));
            }
            continue;
        }
        if spec.offered.method == "api.list" && field.name == "quiet" {
            continue;
        }
        if spec.offered.method == "todo.assign" && field.name == "agent" {
            if let Some(agent) = leaf.get_one::<String>("agent") {
                if leaf.get_one::<String>("owner").is_some() {
                    return Err(Usage("pass the Agent or --owner, not both".into()));
                }
                out.insert("owner".into(), Value::String(agent.clone()));
            }
            continue;
        }
        if let Some(value) = value_of(&field.kind, &field.name, leaf, &mut input)? {
            out.insert(field.name.clone(), value);
        }
    }
    Ok(out)
}
