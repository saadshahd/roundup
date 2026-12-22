use contracts::action::{ActionArg, ActionRow, ArgType, RunParams};
use rpc::{RpcError, code};
use serde_json::{Map, Value, json};

/// The rows an Extension's `register` declared, with a cause for each declaration that is not one
/// (UA3's `pattern`, a malformed argument).
pub(super) fn declared_rows(actions: &[Value]) -> (Vec<ActionRow>, Vec<String>) {
    let mut rows: Vec<ActionRow> = Vec::new();
    let mut causes = Vec::new();
    for spec in actions {
        let name = spec["name"].as_str().unwrap_or_default();
        if !valid_name(name) {
            causes.push(format!(
                "action {name}: the name must be lowercase noun.verb (rule pattern)"
            ));
            continue;
        }
        let args: Vec<ActionArg> = match spec.get("args").cloned() {
            None | Some(Value::Null) => Vec::new(),
            Some(args) => match serde_json::from_value(args) {
                Ok(args) => args,
                Err(err) => {
                    causes.push(format!("action {name}: its args are not valid: {err}"));
                    continue;
                }
            },
        };
        if rows.iter().any(|row| row.name == name) {
            continue;
        }
        rows.push(ActionRow {
            name: name.into(),
            label: spec["label"].as_str().unwrap_or(name).into(),
            keys: String::new(),
            args,
            available: true,
            cause: None,
            source: Some("user".into()),
            summary: None,
        });
    }
    (rows, causes)
}

/// NA1's pattern: `noun.verb`, each lowercase words joined by `-`.
fn valid_name(name: &str) -> bool {
    let word = |part: &str| {
        !part.is_empty()
            && part
                .split('-')
                .all(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_lowercase()))
    };
    name.split_once('.')
        .is_some_and(|(noun, verb)| word(noun) && word(verb))
}

/// NA3: the arguments the hook sees, typed, or `INVALID_PARAMS` naming the one that is wrong.
pub(super) fn check_args(row: &ActionRow, run: &RunParams) -> Result<Map<String, Value>, RpcError> {
    let invalid = |message: String| RpcError::new(code::INVALID_PARAMS, message);
    let mut args = Map::new();
    for pair in &run.args {
        let Some(arg) = row.args.iter().find(|arg| arg.key == pair.key) else {
            let known: Vec<_> = row.args.iter().map(|arg| arg.key.as_str()).collect();
            return Err(invalid(format!(
                "unknown argument \"{}\" for {}; its arguments: {}",
                pair.key,
                row.name,
                if known.is_empty() {
                    "none".into()
                } else {
                    known.join(", ")
                }
            )));
        };
        let value = match arg.kind {
            ArgType::String => json!(pair.value),
            ArgType::Integer => {
                let number: i64 = pair.value.parse().map_err(|_| {
                    invalid(format!(
                        "argument \"{}\" must be an integer, not \"{}\"",
                        arg.key, pair.value
                    ))
                })?;
                if arg.min.is_some_and(|min| number < min)
                    || arg.max.is_some_and(|max| number > max)
                {
                    return Err(invalid(format!(
                        "argument \"{}\" is out of bounds ({}..{})",
                        arg.key,
                        arg.min.map_or("-∞".into(), |n| n.to_string()),
                        arg.max.map_or("∞".into(), |n| n.to_string())
                    )));
                }
                json!(number)
            }
            ArgType::Boolean => match pair.value.as_str() {
                "true" => json!(true),
                "false" => json!(false),
                other => {
                    return Err(invalid(format!(
                        "argument \"{}\" must be true or false, not \"{other}\"",
                        arg.key
                    )));
                }
            },
            ArgType::Choice => {
                let options = arg.options.clone().unwrap_or_default();
                if !options.contains(&pair.value) {
                    return Err(invalid(format!(
                        "argument \"{}\" must be one of {}, not \"{}\"",
                        arg.key,
                        options.join(", "),
                        pair.value
                    )));
                }
                json!(pair.value)
            }
        };
        args.insert(arg.key.clone(), value);
    }
    if let Some(missing) = row
        .args
        .iter()
        .find(|arg| arg.required && !args.contains_key(&arg.key))
    {
        return Err(invalid(format!(
            "argument \"{}\" is required for {}",
            missing.key, row.name
        )));
    }
    Ok(args)
}
