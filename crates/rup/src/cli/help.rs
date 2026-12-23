//! I2, CL4: `rup help`, its text, and the usage errors clap raises.

use std::process::ExitCode;

use clap::Command;
use clap::error::{ContextKind, ErrorKind};

use super::{
    BAD_USAGE, DONE, Field, HELP_HINT, Kind, NAMES_HELP, Spec, WHO_MAY_RUN, report, specs,
};

pub(super) fn first_sentence(description: &str) -> &str {
    let end = description.find(". ").unwrap_or(description.len());
    description[..end].trim_end_matches('.')
}

fn placeholder(field: &Field) -> String {
    match &field.kind {
        Kind::Text(choices) => choices
            .first()
            .cloned()
            .unwrap_or_else(|| field.name.clone()),
        _ => field.name.clone(),
    }
}

/// What the user types before the arguments: `rup pad read`, or `rup events` for a stream.
fn invocation(spec: &Spec) -> String {
    if spec.is_stream() {
        format!("rup {}", spec.noun)
    } else {
        format!("rup {} {}", spec.noun, spec.verb)
    }
}

/// The usage line: `rup pad read <name>`.
fn usage(spec: &Spec) -> String {
    let mut line = invocation(spec);
    for field in &spec.fields {
        let flag = field.flag();
        let part = match (field.positional, field.required, &field.kind) {
            (true, true, Kind::Array(_)) => format!(" <{}>...", flag.trim_end_matches('s')),
            (true, true, _) => format!(" <{flag}>"),
            (true, false, _) => format!(" [<{flag}>]"),
            (false, true, Kind::Bool) => format!(" --{flag}"),
            (false, false, Kind::Bool) => format!(" [--{flag}]"),
            (false, true, Kind::Array(_)) => format!(" --{flag} <{flag}>..."),
            (false, false, Kind::Array(_)) => format!(" [--{flag} <{flag}>]..."),
            (false, true, _) => format!(" --{flag} <{}>", placeholder(field)),
            (false, false, _) => format!(" [--{flag} <{}>]", placeholder(field)),
        };
        line.push_str(&part);
    }
    line
}

pub(super) const ORDER_EXAMPLE: &str = r#"{"kind":"work","ask":"<text>","limits":[]}"#;

const ORDER_KINDS: &str =
    "The order's `kind` is `work` (with `ask` and `limits`) or `clarification` (with `question`).";

const VERDICT_SHAPE: &str = "`--verdicts` takes a JSON array of verdicts, such as [{\"fact\":1,\"kind\":\"held\"}]: `fact` is a number and `kind` is `held`, `drifted` or `clashed`.";

const INTERNAL_LIMIT: &str = "Only a Door may start an internal child (`visibility` `internal`); any other caller leaves visibility at its default. The engines and models `--engine` and `--model` take come from `rup models list`.";

fn scout_engines() -> String {
    let engines = agents::claude_code::engines()
        .iter()
        .map(|(id, _)| *id)
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "`--scout` runs on {engines} only; with no `--engine` it uses the Project's default engine, not the parent's."
    )
}

pub(super) fn describe(spec: &Spec, description: &mut String) {
    if spec.is_door_only() {
        description.push_str(" Only a Door has this command.");
    }
    if spec.offered.method == "agent.checkReport" {
        description.push(' ');
        description.push_str(VERDICT_SHAPE);
    }
    if spec.offered.method == "agent.spawn" {
        description.push(' ');
        description.push_str(ORDER_KINDS);
        description.push(' ');
        description.push_str(INTERNAL_LIMIT);
        description.push(' ');
        description.push_str(&scout_engines());
    }
}

pub(super) fn next_step(spec: &Spec, message: &str) -> Option<String> {
    if spec.offered.method != "agent.spawn" {
        return None;
    }
    if message.contains("missing field `kind`") {
        return Some(
            "name the order's `kind`: `work` or `clarification`; see `rup help agent spawn`"
                .to_owned(),
        );
    }
    message.contains("only a Door may start internal children").then(|| {
        "only a Door may start an internal child; leave visibility at its default, as in `rup help agent spawn`"
            .to_owned()
    })
}

pub(super) fn example(spec: &Spec) -> String {
    if spec.offered.method == "pad.appendSection" {
        return "rup pad append-section notes Plan Added --expected-revision 1".into();
    }
    if spec.offered.method == "agent.spawn" {
        let extras = spec
            .fields
            .iter()
            .find(|field| field.name == "extras")
            .and_then(|field| field.sample.as_deref())
            .map_or_else(String::new, |sample| format!(" --extras '{sample}'"));
        return format!(
            "rup agent spawn /path/to/folder --role job --order '{ORDER_EXAMPLE}' --scout{extras}"
        );
    }
    if spec.offered.method == "agent.checkReport" {
        return format!(
            "{} me --verdicts '[{{\"fact\":1,\"kind\":\"held\"}}]'",
            invocation(spec)
        );
    }
    if spec.is_stream() {
        return format!("{} --after 12 --follow --json", invocation(spec));
    }
    let mut line = invocation(spec);
    let flags = spec.fields.iter().filter(|f| f.required && !f.positional);
    for field in spec.fields.iter().filter(|f| f.positional) {
        let sample = match (&field.kind, field.name.as_str()) {
            (Kind::Array(_), "ids") => "3 4 --any".to_owned(),
            (Kind::Int | Kind::Number, _) => "1".to_owned(),
            (_, "id") => "3".to_owned(),
            (_, "agent") => "me".to_owned(),
            (_, "name") => "notes".to_owned(),
            (Kind::Text(choices), _) if let Some(first) = choices.first() => first.clone(),
            _ => "\"...\"".to_owned(),
        };
        line.push(' ');
        line.push_str(&sample);
    }
    for field in flags {
        if let Some(sample) = &field.sample {
            let bare = serde_json::from_str::<serde_json::Value>(sample)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .filter(|name| field.name == "state" && !name.contains(' '));
            match bare {
                Some(name) => line.push_str(&format!(" --state {name}")),
                None => line.push_str(&format!(" --{} '{sample}'", field.flag())),
            }
        }
    }
    line
}

pub(super) fn wrong_shape(
    spec: &Spec,
    arguments: &serde_json::Map<String, serde_json::Value>,
) -> Option<String> {
    spec.fields
        .iter()
        .filter(|field| field.object)
        .find_map(|field| {
            let given = match arguments.get(&field.name)? {
                serde_json::Value::Object(_) | serde_json::Value::Null => return None,
                serde_json::Value::Array(_) => "an array",
                serde_json::Value::String(_) => "a string",
                serde_json::Value::Number(_) => "a number",
                serde_json::Value::Bool(_) => "a boolean",
            };
            let mut sample: serde_json::Value =
                serde_json::from_str(field.sample.as_deref()?).ok()?;
            if let Some(keys) = sample.as_object_mut() {
                keys.retain(|_, value| value.as_array().is_none_or(|list| !list.is_empty()));
            }
            Some(format!(
                "--{} takes an object such as {sample}, not {given}",
                field.flag()
            ))
        })
}

const EXAMPLES: &str = "  rup pad read notes
  rup terminal read 3 --after 120
  rup agent context
  rup todo list
  rup todo create \"Fix login\"
  rup pad write notes - < notes.md";

const OTHER: &[(&str, &str)] = &[
    ("rup help [<command>]", "Print this help, or a command's"),
    ("rup ping", "Check the Daemon answers"),
    (
        "rup mcp <agent-id>",
        "Serve these commands as MCP tools over stdio",
    ),
    (
        "rup signal <agent-id>",
        "Hook: hand the Daemon a Signal from stdin",
    ),
    ("rup context <agent-id>", "Hook: print the Agent's Context"),
    (
        "rup urgent <agent-id>",
        "Hook: print the Agent's urgent Messages",
    ),
];

/// I2: what roundup and `rup` are, examples, the commands by noun, the exit codes.
pub fn help_text() -> String {
    let specs = specs(true);
    let mut text = String::from(
        "rup: the command line of roundup\n\n\
         roundup runs coding Agents in a Project and shows the user their Status, Todos, Pads, Messages and Terminals. \
         rup is how an Agent reads and changes all of that from its shell: every command acts as you, the Agent whose id is in ROUNDUP_AGENT.\n\n",
    );
    text.push_str(NAMES_HELP);
    text.push_str("\n\nExamples:\n");
    text.push_str(EXAMPLES);
    text.push_str("\n\nCommands:\n");
    let mut nouns: Vec<&str> = Vec::new();
    for spec in specs.iter().filter(|spec| !spec.is_stream()) {
        if !nouns.contains(&spec.noun.as_str()) {
            nouns.push(&spec.noun);
        }
    }
    for noun in nouns {
        text.push_str(&format!("\n  {noun}\n"));
        for spec in specs.iter().filter(|spec| spec.noun == noun) {
            let door = if spec.is_door_only() {
                " [Door only]"
            } else {
                ""
            };
            text.push_str(&format!(
                "    {}\n        {}.{door}\n",
                usage(spec),
                first_sentence(&spec.description)
            ));
        }
    }
    text.push_str("\n  streams\n");
    for spec in specs.iter().filter(|spec| spec.is_stream()) {
        text.push_str(&format!(
            "    {}\n        {}.\n        Example: {}\n",
            usage(spec),
            first_sentence(&spec.description),
            example(spec)
        ));
    }
    text.push_str("\n  actions\n");
    text.push_str(
        "    rup actions [--json]\n        List the App's named actions.\n        Example: rup actions\n    \
         rup do <name> [key=value]...\n        Run a named action of the App.\n        Example: rup do agent.new-with-prompt prompt=\"Fix login\"\n",
    );
    text.push_str(
        "\n  data\n    rup data fork <folder> --name <name> --colour <colour> [--project <key>[:option]...]...\n        Copy the live data folder into a new Fork data folder.\n        Example: rup data fork ~/forks/login --name Login --colour teal\n",
    );
    text.push_str(
        "\n  ext\n    rup ext list | add <npm|git|path> [--yes] | update <extension> [--yes] | remove <extension> | on <extension> [--yes] | off <extension> | key <extension> <setting> [--stdin]\n        Find, add, update, key and remove Extensions.\n        Example: rup ext add ./my-extension --yes\n",
    );
    text.push_str("\n  other\n");
    for (usage, what) in OTHER {
        text.push_str(&format!("    {usage}\n        {what}.\n"));
    }
    text.push_str(
        "\nOptions of every command:\n    \
         --agent <id>   Act as this Agent instead of ROUNDUP_AGENT\n    \
         --json         Print the result as JSON on stdout\n    \
         -h, --help     Print a command's arguments, flags and an example\n\n\
         A text argument takes `-` to read the whole of stdin, so a long body is never quoted.\n\
         `rup help <noun>` lists a noun's commands; `rup help <noun> <verb>` describes one.\n\n\
         Exit codes:\n    \
         0  done\n    \
         1  failed: the Daemon refused, did not answer within 10 s, or was not there\n    \
         2  bad usage: an unknown command, a missing or invalid argument, no Agent id, a Door-only command run by an Agent\n",
    );
    text.push('\n');
    text.push_str(WHO_MAY_RUN);
    text
}

/// `rup help`, `rup help <noun>`, `rup help <noun> <verb>`, and the same for `-h` and `--help`.
pub(super) fn help(root: &mut Command, path: &[String]) -> ExitCode {
    match path {
        [one] if one == "actions" => {
            print!("{}", super::actions::ACTIONS_HELP);
            return ExitCode::from(DONE);
        }
        [one, two] if one == "data" && two == "fork" => {
            print!("{}", super::data::DATA_HELP);
            return ExitCode::from(DONE);
        }
        [one] if one == "do" => {
            print!("{}", super::actions::DO_HELP);
            return ExitCode::from(DONE);
        }
        _ => {}
    }
    root.build();
    let mut at: &mut Command = root;
    for step in path {
        let name = step.clone();
        match at.find_subcommand_mut(&name) {
            Some(next) => at = next,
            None => {
                let words = path.join(" ");
                let words = words.split(&name).next().unwrap_or_default().to_owned() + &name;
                return unknown_command(&words, None);
            }
        }
    }
    if path.is_empty() {
        print!("{}", help_text());
    } else {
        print!("{}", at.render_long_help());
    }
    ExitCode::from(DONE)
}

pub(super) fn usage_error(root: &Command, args: &[String], err: &clap::Error) -> ExitCode {
    match err.kind() {
        ErrorKind::DisplayHelp | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => {
            if args.iter().all(|arg| arg.starts_with('-')) {
                print!("{}", help_text());
            } else {
                print!("{}", err.render());
            }
            ExitCode::from(DONE)
        }
        ErrorKind::MissingSubcommand if args.is_empty() => {
            print!("{}", help_text());
            ExitCode::from(DONE)
        }
        ErrorKind::InvalidSubcommand => {
            let unknown = err
                .get(ContextKind::InvalidSubcommand)
                .map(ToString::to_string)
                .unwrap_or_default();
            let prefix = args
                .iter()
                .find(|arg| !arg.starts_with('-'))
                .filter(|noun| **noun != unknown && root.find_subcommand(noun).is_some())
                .map_or(String::new(), |noun| format!("{noun} "));
            let close = err.get(ContextKind::SuggestedSubcommand).map(|close| {
                let close = close.to_string();
                let closest = close
                    .split(", ")
                    .min_by_key(|candidate| strsim::levenshtein(&unknown, candidate))
                    .unwrap_or(&close)
                    .to_owned();
                format!("{prefix}{closest}")
            });
            unknown_command(&format!("{prefix}{unknown}"), close)
        }
        ErrorKind::UnknownArgument if let Some(code) = extra_positional(root, args, err) => code,
        _ => {
            let rendered = err.render().to_string();
            let rendered = rendered
                .strip_prefix("error: ")
                .unwrap_or(&rendered)
                .trim_end();
            let (head, tail) = rendered.split_once("\n\n").unwrap_or((rendered, ""));
            let usage = tail.lines().next().unwrap_or_default();
            let example = (err.kind() == ErrorKind::MissingRequiredArgument)
                .then(|| example_of(leaf_of(root, args)))
                .flatten();
            let mut plain = format!("rup: {rendered}");
            let mut hint = usage.to_owned();
            if let Some(example) = &example {
                plain.push_str(&format!("\nExample: {example}"));
                hint.push_str(&format!("; example: {example}"));
            }
            let mut message = head.split_whitespace().collect::<Vec<_>>().join(" ");
            if err.kind() == ErrorKind::InvalidValue
                && err
                    .get(ContextKind::InvalidValue)
                    .is_some_and(|value| value.to_string() == "scout")
                && err
                    .get(ContextKind::InvalidArg)
                    .is_some_and(|arg| arg.to_string().contains("--role"))
            {
                let note = format!(
                    "`scout` is not a role (`job`, `consult` and `mode` are); `--scout` starts a read-only scout. {}",
                    scout_engines()
                );
                plain.push_str(&format!("\n{note}"));
                message.push_str(&format!("; {note}"));
            }
            report(&plain, "USAGE", &message, &hint);
            ExitCode::from(BAD_USAGE)
        }
    }
}

const WHERE_IS: &[(&str, &str)] = &[(
    "terminal list",
    "Terminals are listed by \"rup rail tree\": each Agent's node holds its terminal_id",
)];

fn unknown_command(words: &str, close: Option<String>) -> ExitCode {
    let message = format!("unknown command {words:?}");
    let pointer = WHERE_IS.iter().find(|(name, _)| *name == words);
    let mut plain = format!("rup: {message}");
    let mut hint = String::new();
    if let Some((_, pointer)) = pointer {
        plain.push_str(&format!("\n{pointer}"));
        hint.push_str(pointer);
    } else if let Some(close) = close {
        let line = format!("did you mean {close:?}?");
        plain.push_str(&format!("\n{line}"));
        hint.push_str(&format!("{line} "));
    }
    plain.push_str(&format!("\n{HELP_HINT}"));
    if pointer.is_some() {
        hint.push_str("; ");
    }
    hint.push_str(HELP_HINT);
    if !words.contains(' ') && pointer.is_none() {
        // CL4: an unknown command is followed by who may run what.
        plain.push_str(&format!("\n\n{WHO_MAY_RUN}"));
    }
    report(plain.trim_end_matches('\n'), "USAGE", &message, &hint);
    ExitCode::from(BAD_USAGE)
}

fn leaf_of<'a>(root: &'a Command, args: &[String]) -> &'a Command {
    let mut at = root;
    for arg in args.iter().filter(|arg| !arg.starts_with('-')) {
        match at.find_subcommand(arg) {
            Some(next) => at = next,
            None => break,
        }
    }
    at
}

fn example_of(leaf: &Command) -> Option<String> {
    let after = leaf.get_after_help()?.to_string();
    let (_, example) = after.split_once("Example:")?;
    Some(example.trim().to_owned()).filter(|line| !line.is_empty())
}

fn extra_positional(root: &Command, args: &[String], err: &clap::Error) -> Option<ExitCode> {
    let extra = err.get(ContextKind::InvalidArg)?.to_string();
    let leaf = leaf_of(root, args);
    if extra.starts_with('-') || leaf.has_subcommands() || std::ptr::eq(leaf, root) {
        return None;
    }
    let name = leaf.get_bin_name()?.strip_prefix("rup ")?.to_owned();
    let names: Vec<&str> = leaf
        .get_positionals()
        .map(|arg| arg.get_id().as_str())
        .collect();
    let word = if names.iter().all(|name| name.contains("id")) && !names.is_empty() {
        "id"
    } else {
        "argument"
    };
    let takes = match (names.len(), name.as_str()) {
        (0, "agent digest") => "no ids; it covers the Door's own children".to_owned(),
        (0, _) => "no arguments".to_owned(),
        (1, _) => format!("one {word}"),
        (count, _) => format!("{count} {word}s"),
    };
    let message = format!("{name} takes {takes}");
    let usage = err
        .render()
        .to_string()
        .lines()
        .find_map(|line| line.strip_prefix("Usage: ").map(str::to_owned))?;
    report(
        &format!("rup: {message}\nUsage: {usage}"),
        "USAGE",
        &message,
        &format!("usage: {usage}"),
    );
    Some(ExitCode::from(BAD_USAGE))
}
