use std::process::ExitCode;

use contracts::action::{ActionArg, ActionPair, ActionRow, ArgType};
use serde_json::json;

use super::actions::{caller, gone, misfit, request, run_named, type_name};
use super::{BAD_USAGE, DONE, FAILED, Failure, Input, Usage, connect};

struct Command<'a> {
    name: &'a str,
    row: &'a ActionRow,
}

fn commands<'a>(rows: &'a [ActionRow], extension: &str) -> Vec<Command<'a>> {
    rows.iter()
        .filter(|row| row.summary.is_some())
        .filter_map(|row| {
            let (owner, name) = row.name.split_once('.')?;
            (owner == extension).then_some(Command { name, row })
        })
        .collect()
}

fn placeholder(arg: &ActionArg) -> String {
    match (arg.kind, &arg.options) {
        (ArgType::Choice, Some(options)) => options.join("|"),
        (kind, _) => type_name(kind).to_owned(),
    }
}

fn usage(extension: &str, command: &Command) -> String {
    let mut line = format!("rup {extension} {}", command.name);
    for arg in &command.row.args {
        let flag = format!("--{} <{}>", arg.key, placeholder(arg));
        line.push_str(&if arg.required {
            format!(" {flag}")
        } else {
            format!(" [{flag}]")
        });
    }
    line
}

fn describe(extension: &str, command: &Command) -> String {
    format!(
        "    {}\n        {}\n",
        usage(extension, command),
        command.row.summary.as_deref().unwrap_or_default()
    )
}

pub(crate) async fn listed(client: &rpc::Client) -> Result<Vec<ActionRow>, Failure> {
    let rows = request(client, "action.list", json!({"extensionsOnly": true}))
        .await
        .map_err(Failure::Rpc)?;
    serde_json::from_value(rows)
        .map_err(|err| Failure::Gone(format!("the App's list is not readable: {err}")))
}

async fn rows() -> Result<(rpc::Client, Vec<ActionRow>), Failure> {
    let client = connect(&caller(None)).await?;
    let rows = listed(&client).await?;
    Ok((client, rows))
}

pub(crate) struct Refusal {
    pub(crate) text: String,
    pub(crate) code: u8,
}

fn lookup<'a>(
    extension: &str,
    name: &str,
    listed: &'a [Command<'a>],
) -> Result<&'a Command<'a>, Refusal> {
    if listed.is_empty() {
        return Err(Refusal {
            text: format!(
                "rup: the Extension \"{extension}\" is off in this Project or not loaded, so it has no command \"{name}\"\nturn it on in this Project's Extension settings, then run it again"
            ),
            code: FAILED,
        });
    }
    listed
        .iter()
        .find(|command| command.name == name)
        .ok_or_else(|| Refusal {
            text: format!(
                "rup: the Extension \"{extension}\" has no command \"{name}\"\nits commands:\n{}",
                describe_all(extension, listed)
            ),
            code: BAD_USAGE,
        })
}

fn fit(extension: &str, command: &Command, pairs: &[ActionPair]) -> Option<Refusal> {
    misfit(command.row, pairs).map(|why| Refusal {
        text: format!("rup: {why}\nusage: {}", usage(extension, command)),
        code: BAD_USAGE,
    })
}

pub(crate) fn refusal(
    extension: &str,
    name: &str,
    pairs: &[ActionPair],
    rows: &[ActionRow],
) -> Option<Refusal> {
    let listed = commands(rows, extension);
    match lookup(extension, name, &listed) {
        Ok(command) => fit(extension, command, pairs),
        Err(refused) => Some(refused),
    }
}

fn flags(words: &[String]) -> Result<Vec<ActionPair>, Usage> {
    let mut input = Input { read: false };
    let mut pairs: Vec<ActionPair> = Vec::new();
    let mut rest = words.iter();
    while let Some(word) = rest.next() {
        let Some(flag) = word.strip_prefix("--").filter(|flag| !flag.is_empty()) else {
            return Err(Usage(format!("{word:?} is not --key value")));
        };
        let (key, value) = match flag.split_once('=') {
            Some((key, value)) => (key, value),
            None => (
                flag,
                rest.next()
                    .ok_or_else(|| Usage(format!("--{flag} needs a value")))?
                    .as_str(),
            ),
        };
        if pairs.iter().any(|pair| pair.key == key) {
            return Err(Usage(format!("--{key} is given twice")));
        }
        pairs.push(ActionPair {
            key: key.to_owned(),
            value: input.text(value)?,
        });
    }
    Ok(pairs)
}

fn bad_argument(why: &str, extension: &str, command: &Command) -> ExitCode {
    eprintln!("rup: {why}\nusage: {}", usage(extension, command));
    ExitCode::from(BAD_USAGE)
}

pub(super) fn is_extension(word: &str, known: impl Fn(&str) -> bool) -> bool {
    !word.starts_with('-') && !known(word) && !matches!(word, "help" | "actions" | "do" | "data")
}

pub(super) async fn run(extension: &str, args: &[String]) -> ExitCode {
    match rows().await {
        Ok((client, rows)) => act(extension, args, &client, &rows).await,
        Err(failure) => gone(failure),
    }
}

async fn act(
    extension: &str,
    args: &[String],
    client: &rpc::Client,
    rows: &[ActionRow],
) -> ExitCode {
    let Some((name, rest)) = args.split_first() else {
        return describe_listed(extension, rows);
    };
    if matches!(name.as_str(), "-h" | "--help") {
        return describe_listed(extension, rows);
    }
    let listed = commands(rows, extension);
    let command = match lookup(extension, name, &listed) {
        Ok(command) => command,
        Err(refused) => {
            eprintln!("{}", refused.text.trim_end());
            return ExitCode::from(refused.code);
        }
    };
    if rest.iter().any(|word| word == "-h" || word == "--help") {
        print!("{}", describe(extension, command));
        return ExitCode::from(DONE);
    }
    let pairs = match flags(rest) {
        Ok(pairs) => pairs,
        Err(Usage(why)) => return bad_argument(&why, extension, command),
    };
    if let Some(refused) = fit(extension, command, &pairs) {
        eprintln!("{}", refused.text);
        return ExitCode::from(refused.code);
    }
    run_named(client, command.row.name.clone(), pairs, false).await
}

fn describe_all(extension: &str, listed: &[Command]) -> String {
    listed
        .iter()
        .map(|command| describe(extension, command))
        .collect()
}

pub(super) async fn help(extension: &str) -> ExitCode {
    match rows().await {
        Ok((_, rows)) => describe_listed(extension, &rows),
        Err(failure) => gone(failure),
    }
}

fn describe_listed(extension: &str, rows: &[ActionRow]) -> ExitCode {
    let listed = commands(rows, extension);
    if listed.is_empty() {
        eprintln!(
            "rup: the Extension \"{extension}\" is off in this Project or not loaded, so it adds no command"
        );
        return ExitCode::from(FAILED);
    }
    print!("{}", describe_all(extension, &listed));
    ExitCode::from(DONE)
}

pub(super) async fn listing() -> Result<String, Failure> {
    let (_, rows) = rows().await?;
    let mut owners: Vec<&str> = Vec::new();
    for row in rows.iter().filter(|row| row.summary.is_some()) {
        if let Some((owner, _)) = row.name.split_once('.')
            && !owners.contains(&owner)
        {
            owners.push(owner);
        }
    }
    let mut text = String::new();
    for owner in owners {
        text.push_str(&format!("\n  {owner} (Extension)\n"));
        text.push_str(&describe_all(owner, &commands(&rows, owner)));
    }
    Ok(text)
}
