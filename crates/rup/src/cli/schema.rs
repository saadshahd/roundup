//! The input schema of a tool, read as clap arguments: its fields and the kind of each.

use rmcp::model::JsonObject;
use serde_json::Value;

/// What a field of a tool's input schema holds.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Kind {
    Text(Vec<String>),
    Int,
    Number,
    Bool,
    Array(Box<Kind>),
    /// An object, or anything the schema leaves open: the value is JSON.
    Json,
}

#[derive(Clone, Debug)]
pub(super) struct Field {
    /// The schema's name, which the Daemon's params use.
    pub(super) name: String,
    pub(super) kind: Kind,
    pub(super) required: bool,
    /// A positional argument; any other field is `--<name>` in kebab-case.
    pub(super) positional: bool,
    pub(super) doc: String,
    pub(super) sample: Option<String>,
    pub(super) object: bool,
    pub(super) max_bytes: Option<u64>,
}

impl Field {
    pub(super) fn flag(&self) -> String {
        // SD1: `agent spawn --dir <path>`, repeatable, names `extraDirs`.
        if self.name == "extraDirs" {
            return "dir".to_owned();
        }
        if self.name == "names" {
            return "name".to_owned();
        }
        kebab(&self.name)
    }
}

pub(super) fn kebab(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_uppercase() {
            out.push('-');
            out.push(ch.to_ascii_lowercase());
        } else if ch == '_' {
            out.push('-');
        } else {
            out.push(ch);
        }
    }
    out
}

pub(super) fn resolve<'a>(node: &'a Value, root: &'a Value) -> &'a Value {
    let target = node
        .get("$ref")
        .and_then(Value::as_str)
        .and_then(|reference| reference.strip_prefix('#'))
        .and_then(|pointer| root.pointer(pointer))
        .or_else(|| {
            node.get("allOf")
                .and_then(Value::as_array)
                .and_then(|all| match all.as_slice() {
                    [only] => Some(only),
                    _ => None,
                })
        });
    target.map_or(node, |target| resolve(target, root))
}

/// The kind of a schema node, and whether `null` is one of its values.
pub(super) fn kind_of(node: &Value, root: &Value) -> (Kind, bool) {
    let node = resolve(node, root);
    let mut nullable = false;
    for key in ["anyOf", "oneOf"] {
        let Some(branches) = node.get(key).and_then(Value::as_array) else {
            continue;
        };
        let (nulls, rest): (Vec<_>, Vec<_>) = branches
            .iter()
            .partition(|branch| branch.get("type").and_then(Value::as_str) == Some("null"));
        nullable |= !nulls.is_empty();
        if let [only] = rest[..] {
            return (kind_of(only, root).0, nullable);
        }
        let is =
            |branch: &&Value, name: &str| branch.get("type").and_then(Value::as_str) == Some(name);
        let id_like = rest.iter().any(|branch| is(branch, "integer"))
            && rest
                .iter()
                .all(|branch| is(branch, "integer") || is(branch, "string"));
        if id_like {
            return (Kind::Text(Vec::new()), nullable);
        }
        let choices: Option<Vec<String>> = rest
            .iter()
            .map(|branch| {
                branch
                    .get("const")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .collect();
        return match choices {
            Some(choices) if !choices.is_empty() => (Kind::Text(choices), nullable),
            _ => (Kind::Json, nullable),
        };
    }
    if let Some(choices) = node.get("enum").and_then(Value::as_array) {
        let names: Vec<String> = choices
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        nullable |= choices.iter().any(Value::is_null);
        if !names.is_empty() {
            return (Kind::Text(names), nullable);
        }
    }
    let types: Vec<&str> = match node.get("type") {
        Some(Value::String(one)) => vec![one],
        Some(Value::Array(many)) => many.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    nullable |= types.contains(&"null");
    let types: Vec<&str> = types.into_iter().filter(|t| *t != "null").collect();
    let kind = match types[..] {
        ["string"] => Kind::Text(Vec::new()),
        ["integer"] => Kind::Int,
        ["number"] => Kind::Number,
        ["boolean"] => Kind::Bool,
        ["array"] => Kind::Array(Box::new(
            node.get("items")
                .map_or(Kind::Json, |items| kind_of(items, root).0),
        )),
        _ => Kind::Json,
    };
    (kind, nullable)
}

fn variants<'a>(node: &'a Value, root: &'a Value) -> Option<Vec<&'a Value>> {
    let node = resolve(node, root);
    ["anyOf", "oneOf"].iter().find_map(|key| {
        let branches = node.get(key)?.as_array()?;
        let rest: Vec<&Value> = branches
            .iter()
            .filter(|branch| branch.get("type").and_then(Value::as_str) != Some("null"))
            .collect();
        Some(rest)
    })
}

fn is_object(node: &Value, root: &Value) -> bool {
    match variants(node, root) {
        Some(rest) => !rest.is_empty() && rest.iter().all(|branch| is_object(branch, root)),
        None => resolve(node, root).get("properties").is_some(),
    }
}

pub(super) fn sample_of(node: &Value, root: &Value, name: &str) -> Value {
    let node = resolve(node, root);
    if let Some(rest) = variants(node, root) {
        let consts: Vec<&Value> = rest
            .iter()
            .filter_map(|branch| branch.get("const"))
            .collect();
        if consts.len() == rest.len()
            && let Some(first) = consts.first()
        {
            return (*first).clone();
        }
        return rest
            .first()
            .map_or(Value::Null, |first| sample_of(first, root, name));
    }
    if let Some(value) = node.get("const") {
        return value.clone();
    }
    if let Some(first) = node
        .get("enum")
        .and_then(Value::as_array)
        .and_then(|e| e.first())
    {
        return first.clone();
    }
    if let Some(Value::Object(properties)) = node.get("properties") {
        let required: Vec<&str> = node
            .get("required")
            .and_then(Value::as_array)
            .map(|names| names.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let mut picked: Vec<(&String, Value)> = properties
            .iter()
            .filter(|(key, _)| required.is_empty() || required.contains(&key.as_str()))
            .map(|(key, child)| (key, sample_of(child, root, key)))
            .collect();
        picked.sort_by_key(|(_, value)| value.as_array().is_some_and(Vec::is_empty));
        return Value::Object(
            picked
                .into_iter()
                .map(|(key, value)| (key.clone(), value))
                .collect(),
        );
    }
    let types: Vec<&str> = match node.get("type") {
        Some(Value::String(one)) => vec![one],
        Some(Value::Array(many)) => many.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    match types.iter().find(|t| **t != "null") {
        Some(&"string") if name == "mcp" => Value::String("atlassian".into()),
        Some(&"string") => Value::String("...".into()),
        Some(&"integer" | &"number") => Value::from(1),
        Some(&"boolean") => Value::Bool(true),
        Some(&"array") => {
            let item = node.get("items").map(|items| sample_of(items, root, name));
            match item {
                Some(item) if name == "mcp" => Value::Array(vec![item]),
                _ => Value::Array(Vec::new()),
            }
        }
        _ => Value::Object(Default::default()),
    }
}

fn max_bytes_of(node: &Value, root: &Value) -> Option<u64> {
    let node = resolve(node, root);
    let cap = |node: &Value| node.get("maxLength").and_then(Value::as_u64);
    cap(node).or_else(|| {
        let items = node.get("items")?;
        cap(resolve(items, root))
    })
}

/// I1: a required string or integer is a positional argument in schema order; every other field is a flag.
pub(super) fn fields_of(schema: &JsonObject) -> Vec<Field> {
    let root = Value::Object(schema.clone());
    let required: Vec<&str> = schema
        .get("required")
        .and_then(Value::as_array)
        .map(|names| names.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let Some(Value::Object(properties)) = schema.get("properties") else {
        return Vec::new();
    };
    let mut fields: Vec<Field> = properties
        .iter()
        .map(|(name, node)| {
            let (kind, nullable) = kind_of(node, &root);
            let required = required.contains(&name.as_str()) && !nullable;
            let positional = required && matches!(kind, Kind::Text(_) | Kind::Int | Kind::Number);
            let doc = resolve(node, &root)
                .get("description")
                .or_else(|| node.get("description"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let (sample, object) = match &kind {
                Kind::Json => (
                    Some(sample_of(node, &root, name).to_string()),
                    is_object(node, &root),
                ),
                Kind::Array(item) if **item == Kind::Json => {
                    let items = resolve(node, &root).get("items");
                    match items.filter(|items| is_object(items, &root)) {
                        Some(items) => (
                            Some(Value::Array(vec![sample_of(items, &root, name)]).to_string()),
                            false,
                        ),
                        None => (None, false),
                    }
                }
                _ => (None, false),
            };
            Field {
                name: name.clone(),
                kind,
                required,
                positional,
                doc,
                sample,
                object,
                max_bytes: max_bytes_of(node, &root),
            }
        })
        .collect();
    // Positionals first, in the order `required` lists them.
    fields.sort_by_key(|field| {
        if field.positional {
            required.iter().position(|name| *name == field.name)
        } else {
            None
        }
        .map_or((1, 0), |at| (0, at))
    });
    fields
}

/// I12: `--on` is true and `--on=false` is false, so an optional boolean can be turned off.
pub(super) fn bool_arg(arg: clap::Arg, flag: String) -> clap::Arg {
    arg.long(flag)
        .action(clap::ArgAction::Set)
        .num_args(0..=1)
        .require_equals(true)
        .default_missing_value("true")
        .value_parser(clap::value_parser!(bool))
        .required(false)
}

pub(super) fn bool_flag(matches: &clap::ArgMatches, name: &str) -> bool {
    matches.get_one::<bool>(name).copied().unwrap_or(false)
}
