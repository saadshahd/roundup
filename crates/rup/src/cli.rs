//! I1–I7: every tool `rup mcp` offers is also a command, `rup <noun> <verb>`, built at run time from
//! the same list (`mcp::tools`): arguments and flags from its input schema, help from its description.

use std::io::Read;
use std::process::ExitCode;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use clap::{Arg, ArgAction, ArgMatches, Command};
use contracts::{Actor, ActorKind};
use rmcp::model::JsonObject;
use rpc::RpcError;
use serde_json::{Map, Value};

use crate::mcp::{self, Audience, CALL_TIMEOUT, Delivery, Offered};

mod actions;
mod busy;
mod data;
mod describe;
mod ext;
mod extension;
mod help;
mod models;
mod plain;
mod schema;
pub use busy::print_busy;
pub use help::help_text;
use help::{example, first_sentence, help, usage_error};
use schema::{Field, Kind, bool_arg, bool_flag, fields_of, kebab};

/// One command of the tree.
struct Spec {
    noun: String,
    verb: String,
    offered: Offered,
    description: String,
    fields: Vec<Field>,
}

impl Spec {
    /// I9: a top-level command with no verb (`rup events`) that prints what the Daemon pushes.
    fn is_stream(&self) -> bool {
        self.offered.delivery == Delivery::Stream
    }

    fn is_door_only(&self) -> bool {
        self.offered.audience == Audience::DoorOnly
    }

    fn waits_for_user(&self) -> bool {
        self.offered.delivery == Delivery::WaitsForUser
    }

    /// The last word of the verb: `add` of `ref add`.
    fn leaf(&self) -> &str {
        self.verb.rsplit(' ').next().unwrap_or_default()
    }

    /// The word between noun and verb, when the verb has one.
    fn group(&self) -> Option<&str> {
        self.verb.split_once(' ').map(|(group, _)| group)
    }
}

/// I6: `terminal write <id> "text"` types text and Enter; `--base64` sends raw bytes.
fn terminal_write_fields(mut fields: Vec<Field>) -> Vec<Field> {
    fields.retain(|field| field.name != "data");
    let at = fields.iter().take_while(|field| field.positional).count();
    let extra = |name: &str, kind, positional, doc: &str| Field {
        name: name.into(),
        kind,
        required: false,
        positional,
        doc: doc.into(),
        sample: None,
        object: false,
    };
    fields.splice(
        at..at,
        [
            extra(
                "text",
                Kind::Text(Vec::new()),
                true,
                "The text to type; `-` reads it from stdin. Enter is pressed after it.",
            ),
            extra(
                "no-enter",
                Kind::Bool,
                false,
                "Leave the Enter out after the text.",
            ),
            extra(
                "base64",
                Kind::Text(Vec::new()),
                false,
                "Send these base64 bytes as they are, instead of text.",
            ),
        ],
    );
    fields
}

fn specs(door: bool) -> Vec<Spec> {
    mcp::commands(door)
        .into_iter()
        .map(|offer| {
            let (noun, verb) = offer.method.split_once('.').unwrap_or((offer.method, ""));
            let stream = offer.delivery == Delivery::Stream;
            let verb = if stream { "" } else { verb };
            let mut fields = fields_of(&offer.tool.input_schema);
            if stream {
                fields.push(Field {
                    name: "follow".into(),
                    kind: Kind::Bool,
                    required: false,
                    positional: false,
                    doc: "Keep streaming Events as they are saved, after the saved ones.".into(),
                    sample: None,
                    object: false,
                });
            }
            if offer.method == "terminal.write" {
                fields = terminal_write_fields(fields);
            }
            if offer.method == "api.list" {
                fields.push(Field {
                    name: "quiet".into(),
                    kind: Kind::Bool,
                    required: false,
                    positional: false,
                    doc: "Print only the names.".into(),
                    sample: None,
                    object: false,
                });
            }
            if offer.method == "agent.wake" {
                // B45: `rup agent wake <id>... [--any]` names the Agents without a flag.
                for field in fields.iter_mut().filter(|field| field.name == "ids") {
                    field.positional = true;
                    field.required = true;
                }
                fields.sort_by_key(|field| !field.positional);
            }
            if offer.method == "board.library" {
                for field in &mut fields {
                    field.positional = field.name == "home";
                }
            }
            if offer.method == "project.start" {
                for field in &mut fields {
                    field.positional = field.name == "path";
                }
                fields.sort_by_key(|field| !field.positional);
            }
            if offer.method == "todo.assign" {
                let at = fields.iter().take_while(|field| field.positional).count();
                fields.insert(
                    at,
                    Field {
                        name: "owner-ref".into(),
                        kind: Kind::Text(Vec::new()),
                        required: false,
                        positional: true,
                        doc: "The Agent that owns it: `me`, a Rail name, `name:<Rail name>` or an Agent id. Leave it out and `--owner` out to unassign.".into(),
                        sample: None,
                        object: false,
                    },
                );
            }
            if offer.method == "terminal.read" {
                // `rup terminal read 3 --after 120`: a read without it returns what is new since your last read (X16).
                for field in fields.iter_mut().filter(|field| field.name == "after") {
                    field.positional = false;
                    field.required = false;
                }
                fields.sort_by_key(|field| !field.positional);
            }
            if offer.method == "todo.assign" {
                let at = fields.iter().take_while(|field| field.positional).count();
                fields.insert(
                    at,
                    Field {
                        name: "agent".into(),
                        kind: Kind::Text(Vec::new()),
                        required: false,
                        positional: true,
                        doc: "The Agent to own the Todo, by id or name; the same as `--owner <agent>`."
                            .into(),
                        sample: None,
                        object: false,
                    },
                );
            }
            // T28: `rup todo ref add|remove <id> <url>`, the one command with a group between noun and verb.
            let verb = match offer.method {
                "todo.addRef" => "ref add".to_owned(),
                "todo.removeRef" => "ref remove".to_owned(),
                _ => kebab(verb),
            };
            Spec {
                noun: noun.to_owned(),
                verb,
                description: if offer.method == "terminal.write" {
                    "Type text into a Terminal you or your Reach own, then press Enter. `--no-enter` leaves Enter out; `--base64 <data>` sends raw bytes."
                        .to_owned()
                } else {
                    offer.tool.description.as_deref().unwrap_or_default().to_owned()
                },
                fields,
                offered: offer,
            }
        })
        .collect()
}

fn type_name(kind: &Kind) -> &'static str {
    match kind {
        Kind::Text(_) => "text",
        Kind::Int => "integer",
        Kind::Number => "number",
        Kind::Bool => "flag",
        Kind::Array(_) => "list, repeat the flag",
        Kind::Json => "JSON",
    }
}

fn arg_for(field: &Field) -> Arg {
    let flag = field.flag();
    let help = match (&field.kind, field.positional) {
        (Kind::Text(_) | Kind::Array(_), true) => field.doc.clone(),
        _ => match &field.sample {
            Some(sample) => format!("{} (JSON, e.g. {sample})", field.doc),
            None => format!("{} ({})", field.doc, type_name(&field.kind)),
        }
        .trim()
        .to_owned(),
    };
    let help = match &field.kind {
        Kind::Text(choices) if field.name == "role" && choices.iter().any(|c| c == "job") => {
            format!("{help}. `scout` is a flag, not a role: `--scout` starts a read-only scout")
        }
        _ => help,
    };
    let arg = Arg::new(field.name.clone())
        .value_name(flag.clone())
        .help(help)
        .required(field.required);
    let item = match &field.kind {
        Kind::Array(item) => item,
        kind => kind,
    };
    let arg = match item {
        Kind::Int => arg
            .value_parser(clap::value_parser!(i64))
            .allow_negative_numbers(true),
        Kind::Number => arg
            .value_parser(clap::value_parser!(f64))
            .allow_negative_numbers(true),
        Kind::Text(choices) if !choices.is_empty() => {
            arg.value_parser(clap::builder::PossibleValuesParser::new(choices.clone()))
        }
        _ => arg,
    };
    match (&field.kind, field.positional) {
        (Kind::Array(_), true) => arg
            .num_args(1..)
            .value_name(flag.trim_end_matches('s').to_owned()),
        (_, true) => arg,
        (Kind::Bool, false) => {
            let arg = bool_arg(arg, flag);
            if field.name == "quiet" {
                arg.short('q')
            } else {
                arg
            }
        }
        // A repeated text flag is often an argv (`--command sh --command -c`), so its values may start with `-`.
        (Kind::Array(item), false) => arg
            .long(flag)
            .action(ArgAction::Append)
            .allow_hyphen_values(matches!(**item, Kind::Text(_))),
        (_, false) => arg.long(flag),
    }
}

fn verb_command(spec: &Spec) -> Command {
    let mut description = spec.description.clone();
    help::describe(spec, &mut description);
    let mut command = Command::new(spec.leaf().to_owned())
        .about(first_sentence(&spec.description).to_owned())
        .long_about(description)
        .after_help(format!("Example:\n  {}", example(spec)));
    for field in &spec.fields {
        let arg = arg_for(field);
        command = command.arg(
            if spec.offered.method == "terminal.read" && field.name == "after" {
                arg.visible_alias("from")
            } else {
                arg
            },
        );
    }
    command
}

/// CL4: what `rup help` prints.
const WHO_MAY_RUN: &str = "\
rup drives rupd, the roundup Daemon, from a shell or an MCP client.

usage: rup [--json] <command>

commands, and whether a shell outside every Agent (the User) may run each:
  ping        show which Daemon answered
              User: yes
  busy        show what the Daemon did since it started, busiest first
              User: yes
  mcp         serve the roundup tools over MCP on stdio (rup mcp <agent-id> for an Agent)
              User: yes
  signal      an Agent's hook (rup signal <agent-id>)
              User: no
  context     an Agent's hook (rup context <agent-id>)
              User: no
  urgent      an Agent's hook (rup urgent <agent-id>)
              User: no
  permission  a child Agent's PermissionRequest hook (rup permission <agent-id>)
              User: no
  agy-approve an agy Agent's PreToolUse hook (rup agy-approve [--door])
              User: no
  help        print this text

options, before the command:
  --json  with ping, print {actor, socket, result}, who rup acted as included

RUPD_SOCKET names the Daemon's socket; unset, rup uses ~/.roundup/rupd.sock.
`rup ping` shows which Daemon answered.
";

const NAMES_HELP: &str = "Human-readable command output names Agents by Rail name. IDs remain command arguments and machine fields in --json.";

fn tree(specs: &[Spec]) -> Command {
    let mut root = Command::new("rup")
        .bin_name("rup")
        .disable_help_subcommand(true)
        .disable_version_flag(true)
        .subcommand_required(true)
        .arg(
            Arg::new("agent")
                .long("agent")
                .value_name("id")
                .global(true)
                .help("Act as this Agent; the default is the id in ROUNDUP_AGENT"),
        )
        .arg(
            Arg::new("json")
                .long("json")
                .global(true)
                .action(ArgAction::SetTrue)
                .help("Print the method's result as JSON on stdout"),
        );
    let mut nouns: Vec<&str> = Vec::new();
    for spec in specs.iter().filter(|spec| !spec.is_stream()) {
        if !nouns.contains(&spec.noun.as_str()) {
            nouns.push(&spec.noun);
        }
    }
    for spec in specs.iter().filter(|spec| spec.is_stream()) {
        root = root.subcommand(verb_command(spec).name(spec.noun.clone()));
    }
    for noun in nouns {
        let mut group = Command::new(noun.to_owned())
            .about(format!("Commands on {noun}s"))
            .flatten_help(true)
            .after_help(NAMES_HELP)
            .subcommand_required(true);
        let mut inner: Vec<Command> = Vec::new();
        for spec in specs.iter().filter(|spec| spec.noun == noun) {
            match spec.group() {
                None => group = group.subcommand(verb_command(spec)),
                Some(name) => {
                    let at = match inner.iter().position(|c| c.get_name() == name) {
                        Some(at) => at,
                        None => {
                            inner.push(
                                Command::new(name.to_owned())
                                    .about(format!("Commands on a {noun}'s {name}s"))
                                    .subcommand_required(true),
                            );
                            inner.len() - 1
                        }
                    };
                    let next = inner.remove(at).subcommand(verb_command(spec));
                    inner.insert(at, next);
                }
            }
        }
        for next in inner {
            group = group.subcommand(next);
        }
        root = root.subcommand(group);
    }
    root
}

/// A noun of `rup`, or a mistyping of one, which then gets clap's suggestion rather than an Extension's lookup.
fn near_noun(root: &clap::Command, word: &str) -> bool {
    root.get_subcommands()
        .any(|noun| strsim::levenshtein(word, noun.get_name()) <= 2)
}

/// Exit codes of I4.
const DONE: u8 = 0;
const FAILED: u8 = 1;
const BAD_USAGE: u8 = 2;

pub async fn run(args: Vec<String>) -> ExitCode {
    if let Some((which, rest)) = actions::command(&args) {
        return actions::run_command(which, &rest).await;
    }
    if let Some(rest) = data::command(&args) {
        return data::run(&rest).await;
    }
    if let Some(rest) = ext::command(&args) {
        return ext::run(&rest).await;
    }
    if let Some(rest) = models::command(&args) {
        return models::run(&rest).await;
    }
    let tree_specs = specs(true);
    let mut root = tree(&tree_specs);
    if let Some((first, rest)) = args.split_first()
        && first == "help"
    {
        if rest.is_empty() {
            let code = help(&mut root, rest);
            print!("{}", extension::listing().await);
            return code;
        }
        if rest == ["ext"] {
            print!("{}", ext::EXT_HELP);
            return ExitCode::from(DONE);
        }
        if let [word] = rest
            && extension::is_extension(word, |w| near_noun(&root, w))
            && let Some(code) = extension::help(word).await
        {
            return code;
        }
        return help(&mut root, rest);
    }
    if let Some((first, rest)) = args.split_first()
        && !rest.is_empty()
        && extension::is_extension(first, |w| near_noun(&root, w))
        && let Some(code) = extension::run(first, rest).await
    {
        return code;
    }
    let matches = match root
        .try_get_matches_from_mut(std::iter::once("rup".to_owned()).chain(args.clone()))
    {
        Ok(matches) => matches,
        Err(err) => return usage_error(&root, &args, &err),
    };
    let Some((noun, group)) = matches.subcommand() else {
        return bad_usage("no command");
    };
    if let Some(spec) = tree_specs
        .iter()
        .find(|spec| spec.is_stream() && spec.noun == noun)
    {
        return events(spec, group).await;
    }
    let Some((verb, leaf)) = group.subcommand() else {
        return bad_usage("no command");
    };
    let (verb, leaf) = match leaf.subcommand() {
        Some((inner, leaf)) => (format!("{verb} {inner}"), leaf),
        None => (verb.to_owned(), leaf),
    };
    let Some(spec) = tree_specs
        .iter()
        .find(|spec| spec.noun == noun && spec.verb == verb)
    else {
        return bad_usage(&format!("no command {noun} {verb}"));
    };
    call(spec, leaf, &matches).await
}

fn bad_usage(why: &str) -> ExitCode {
    eprintln!("rup: {why}\nrun \"rup help\" to see the commands");
    ExitCode::from(BAD_USAGE)
}

/// A usage failure while turning the parsed command into a call.
struct Usage(String);

struct Input {
    read: bool,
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

    fn text(&mut self, raw: &str) -> Result<String, Usage> {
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

fn arguments(spec: &Spec, leaf: &ArgMatches) -> Result<JsonObject, Usage> {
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

/// Why a call did not return a result.
enum Failure {
    /// A Door-only command run by an Agent: bad usage, not a failure of the Daemon.
    Usage(String),
    Rpc(RpcError),
    Gone(String),
}

fn code_name(code: i64) -> &'static str {
    match code {
        rpc::code::PARSE_ERROR => "PARSE_ERROR",
        rpc::code::METHOD_NOT_FOUND => "METHOD_NOT_FOUND",
        rpc::code::INVALID_PARAMS => "INVALID_PARAMS",
        rpc::code::NOT_FOUND => "NOT_FOUND",
        rpc::code::FORBIDDEN => "FORBIDDEN",
        rpc::code::CONFLICT => "CONFLICT",
        rpc::code::UNKNOWN_OUTCOME => "UNKNOWN_OUTCOME",
        rpc::code::BUSY => "BUSY",
        rpc::code::NOT_ACCEPTED => "NOT_ACCEPTED",
        rpc::code::NOT_RUNNING => "NOT_RUNNING",
        rpc::code::NOT_ACKED => "NOT_ACKED",
        rpc::code::EVENTS_EXPIRED => "EVENTS_EXPIRED",
        rpc::code::INBOX_UNAVAILABLE => "INBOX_UNAVAILABLE",
        rpc::code::NOT_SENT => "NOT_SENT",
        _ => "INTERNAL",
    }
}

/// I3: one line on what went wrong, one on what to do next.
fn fail(spec: &Spec, failure: &Failure) -> ExitCode {
    match failure {
        Failure::Usage(why) => return bad_usage(why),
        Failure::Gone(why) => eprintln!("rup: {why}"),
        Failure::Rpc(err) => {
            eprintln!("rup: {} ({})", err.message, code_name(err.code));
            eprintln!(
                "{}",
                match err.code {
                    _ if let Some(next) = help::next_step(spec, &err.message) => next,
                    rpc::code::FORBIDDEN => "this Agent may not act on that node".to_owned(),
                    rpc::code::EVENTS_EXPIRED => return ExitCode::from(FAILED),
                    rpc::code::NOT_FOUND => format!("list them with `rup {} list`", spec.noun),
                    rpc::code::METHOD_NOT_FOUND if spec.offered.method == "api.describe" => {
                        "list them with \"rup api list\"".to_owned()
                    }
                    rpc::code::UNKNOWN_OUTCOME => format!(
                        "the call may or may not have been applied; read before you retry: `rup help {} list`",
                        spec.noun
                    ),
                    _ => format!(
                        "see its arguments with `rup help {} {}`",
                        spec.noun, spec.verb
                    ),
                }
            );
        }
    }
    ExitCode::from(FAILED)
}

fn gone(socket: &str, why: impl std::fmt::Display) -> Failure {
    Failure::Gone(format!(
        "no Daemon answered at {socket}: {why}\nstart roundup, or point RUPD_SOCKET at its socket"
    ))
}

async fn connect(actor: &Actor) -> Result<rpc::Client, Failure> {
    connect_holding(actor, None).await
}

async fn connect_holding(
    actor: &Actor,
    call: Option<(&str, &JsonObject)>,
) -> Result<rpc::Client, Failure> {
    if crate::machine::active() {
        // MC22: on a machine every call is live through the bridge, or away.
        return crate::machine::live_client(actor)
            .await
            .ok_or_else(|| Failure::Gone(crate::machine::AWAY.to_owned()));
    }
    let socket = rpc::socket_path().map_err(|err| Failure::Gone(err.to_string()))?;
    let shown = socket.display().to_string();
    let handshake = async {
        let client = rpc::Client::connect(&socket).await.map_err(|err| {
            if let Some((tool, arguments)) = call {
                crate::pending::hold(
                    &socket,
                    actor,
                    tool,
                    &serde_json::to_string(arguments).unwrap_or_default(),
                );
            }
            match err.kind() {
                std::io::ErrorKind::PermissionDenied => gone(
                    &shown,
                    "the sandbox denied the socket (Operation not permitted)",
                ),
                _ => gone(&shown, err),
            }
        })?;
        crate::machine::identify(&client, actor)
            .await
            .map_err(Failure::Rpc)?;
        Ok(client)
    };
    let client = tokio::time::timeout(CALL_TIMEOUT, handshake)
        .await
        .map_err(|_| {
            gone(
                &shown,
                format!("no answer within {} s", CALL_TIMEOUT.as_secs()),
            )
        })??;
    crate::pending::hand_over(&client, &socket).await;
    Ok(client)
}

async fn invoke(
    spec: &Spec,
    actor: &Actor,
    arguments: JsonObject,
    json: bool,
) -> Result<(Value, Value), Failure> {
    let client =
        connect_holding(actor, Some((spec.offered.tool.name.as_ref(), &arguments))).await?;
    let agent = &actor.id;
    if spec.is_door_only() {
        match mcp::is_door(&client, agent).await {
            Ok(true) => {}
            Ok(false) => {
                return Err(Failure::Usage(format!(
                    "only a Door has \"rup {} {}\"",
                    spec.noun, spec.verb
                )));
            }
            Err(why) => return Err(Failure::Gone(why)),
        }
    }
    let params = spec.offered.params(agent, Some(arguments));
    let display = if json {
        params.clone()
    } else {
        mcp::display_params(&client, spec.offered.method, &params)
            .await
            .map_err(Failure::Rpc)?
    };
    let sent =
        mcp::todo_page::request_params(spec.offered.method, &params).map_err(Failure::Rpc)?;
    let call = client.request(spec.offered.method, &sent);
    let result = if spec.waits_for_user() {
        call.await
    } else {
        tokio::time::timeout(CALL_TIMEOUT, call)
            .await
            .map_err(|_| {
                Failure::Gone(format!(
                    "no answer within {} s; the call may have been applied",
                    CALL_TIMEOUT.as_secs()
                ))
            })?
    };
    let value = result.map_err(Failure::Rpc)?;
    let value = if json {
        let mut value = value;
        mcp::link_pads_and_todos(&client, &mut value).await;
        value
    } else {
        mcp::display_data(&client, spec.offered.method, value)
            .await
            .map_err(Failure::Rpc)?
    };
    Ok((display, value))
}

async fn call(spec: &Spec, leaf: &ArgMatches, matches: &ArgMatches) -> ExitCode {
    let arguments = match arguments(spec, leaf) {
        Ok(arguments) => arguments,
        Err(Usage(why)) => return bad_usage(&why),
    };
    if let Some(why) = help::wrong_shape(spec, &arguments) {
        return fail(
            spec,
            &Failure::Rpc(RpcError {
                code: rpc::code::INVALID_PARAMS,
                message: format!("invalid params: {why}"),
                data: None,
            }),
        );
    }
    let agent = leaf
        .get_one::<String>("agent")
        .cloned()
        .or_else(|| matches.get_one::<String>("agent").cloned())
        .or_else(|| {
            std::env::var("ROUNDUP_AGENT")
                .ok()
                .filter(|id| !id.is_empty())
        });
    let actor = match (spec.offered.method, agent) {
        ("message.resolveResult" | "message.resumeWork", _) => Actor::user(),
        (_, Some(id)) => Actor {
            kind: ActorKind::Agent,
            id,
            parent: None,
        },
        // I11: reading what the Daemon serves touches nothing, so it needs no Agent.
        ("api.list" | "api.describe", None) => Actor::user(),
        (_, None) => {
            return bad_usage("no Agent id: run it in an Agent's shell, or pass --agent <id>");
        }
    };
    let json = leaf.get_flag("json");
    let owner_ref = arguments.get("owner").is_some_and(Value::is_string);
    match invoke(spec, &actor, arguments, json).await {
        Ok((params, result)) => {
            // I11: `-q` shapes the printing, so it is not a param.
            let params = if spec.offered.method == "api.list" && bool_flag(leaf, "quiet") {
                serde_json::json!({ "quiet": true })
            } else {
                params
            };
            print_result(spec.offered.method, &params, &result, json);
            ExitCode::from(DONE)
        }
        Err(Failure::Rpc(err)) if owner_ref && err.code == rpc::code::NOT_FOUND => {
            bad_usage(&format!(
                "{}; an owner is `me`, a Rail name, `name:<Rail name>`, an Agent id or an Actor as JSON",
                err.message
            ))
        }
        Err(failure) => fail(spec, &failure),
    }
}

fn line(item: &Value) -> String {
    match item {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// I3, I7: the text the MCP tool returns, or the plain forms of reading a Terminal.
fn print_result(method: &str, params: &Value, result: &Value, json: bool) {
    if json {
        println!("{result}");
        return;
    }
    match method {
        "terminal.read" | "terminal.screen" | "terminal.search" => plain::terminal(method, result),
        "api.list" => {
            let quiet = params["quiet"] == true;
            for found in result["methods"].as_array().into_iter().flatten() {
                let (name, summary) = (found["name"].as_str(), found["summary"].as_str());
                match (quiet, name, summary) {
                    (true, Some(name), _) => println!("{name}"),
                    (false, Some(name), Some(summary)) => println!("{name}  {summary}"),
                    _ => {}
                }
            }
        }
        "api.describe" => describe::print(result),
        "agent.wake" => {
            println!("woken: {}", result["id"]);
            if let Some(why) = result["why"].as_str() {
                println!("why: {why}");
            }
        }
        _ => {
            let text = mcp::success_text(method, params, result.clone());
            let plain = result.to_string();
            match result {
                Value::Array(items) if text == plain => {
                    for item in items {
                        println!("{}", line(item));
                    }
                }
                _ => println!("{text}"),
            }
        }
    }
}

/// I9: print the saved Events past `--after` one JSON object per line, and with `--follow` the live ones after them.
/// It adds no timer, poll or retry: a lost connection is exit 1 and the caller decides to reconnect.
async fn events(spec: &Spec, leaf: &ArgMatches) -> ExitCode {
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
    let subscribe = async {
        let socket = rpc::socket_path().map_err(|err| Failure::Gone(err.to_string()))?;
        let shown = socket.display().to_string();
        let client = rpc::Client::connect(&socket)
            .await
            .map_err(|err| gone(&shown, err))?;
        let answer = client
            .request(
                spec.offered.method,
                contracts::SubscribeParams { after, kept },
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
        let written = serde_json::to_string(&event)
            .map_err(std::io::Error::other)
            .and_then(|json| writeln!(out, "{json}"))
            .and_then(|()| out.flush());
        match written {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::BrokenPipe => {
                return ExitCode::from(DONE);
            }
            Err(err) => {
                eprintln!("rup: cannot write to stdout: {err}");
                return ExitCode::from(FAILED);
            }
        }
        last = Some(seq);
        if !follow && seq >= head {
            return ExitCode::from(DONE);
        }
    }
    let at = last.unwrap_or(head);
    eprintln!("rup: connection lost after event {at}; resume with --after {at}");
    ExitCode::from(FAILED)
}
