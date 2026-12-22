use std::path::Path;

use serde_json::Value;

const TEMPLATE: &str = include_str!("ci_setup/roundup-ci.yml");
const DEFAULT_SECRET: &str = "CLAUDE_CODE_OAUTH_TOKEN";
const DEFAULT_RUNNER: &str = "ubuntu-latest";
const USAGE: &str = "usage: rup ci setup [--secret <name>] [--runner <label>] \
[--container <image>] [--env <NAME=value>]...";
const COMMIT: &str = env!("ROUNDUP_BUILD_COMMIT");

fn plain(word: &str) -> bool {
    !word.is_empty()
        && !word.starts_with('-')
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-@/:".contains(c))
}

fn plugin_lines(settings: &Value) -> Result<String, String> {
    let enabled = settings
        .get("enabledPlugins")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(_, on)| on.as_bool() == Some(true))
        .map(|(name, _)| name.as_str());
    let (mut markets, mut installs) = (Vec::new(), Vec::new());
    for plugin in enabled {
        if !plain(plugin) {
            return Err(format!(
                "plugin name {plugin:?} has characters setup refuses"
            ));
        }
        if let Some((_, market)) = plugin.split_once('@') {
            let source = settings
                .pointer(&format!(
                    "/extraKnownMarketplaces/{}/source",
                    market.replace('~', "~0").replace('/', "~1")
                ))
                .and_then(|s| s.get("repo").or_else(|| s.get("url")))
                .and_then(Value::as_str);
            if let Some(source) = source {
                if !plain(source) {
                    return Err(format!(
                        "marketplace source {source:?} has characters setup refuses"
                    ));
                }
                let line = format!("claude plugin marketplace add {source}");
                if !markets.contains(&line) {
                    markets.push(line);
                }
            }
        }
        installs.push(format!("claude plugin install {plugin}"));
    }
    Ok(markets
        .into_iter()
        .chain(installs)
        .collect::<Vec<_>>()
        .join("\n          "))
}

#[derive(Debug, Default)]
pub struct Options {
    pub secret: Option<String>,
    pub runner: Option<String>,
    pub container: Option<String>,
    pub env: Vec<(String, String)>,
}

impl Options {
    pub fn parse(args: &[&str]) -> Result<Self, String> {
        let bad = |why: String| format!("{why}\n{USAGE}");
        let mut options = Self::default();
        let mut rest = args.iter();
        while let Some(&flag) = rest.next() {
            let Some(&value) = rest.next() else {
                return Err(bad(format!("{flag} needs a value")));
            };
            if value.contains(['\n', '\r']) {
                return Err(bad(format!("the value of {flag} holds a newline")));
            }
            let slot = match flag {
                "--secret" => &mut options.secret,
                "--runner" => &mut options.runner,
                "--container" => &mut options.container,
                "--env" => {
                    let pair = value
                        .split_once('=')
                        .filter(|(name, _)| shell_name(name))
                        .ok_or_else(|| bad(format!("--env {value:?} is not NAME=value")))?;
                    if options.env.iter().any(|(name, _)| name == pair.0) {
                        return Err(bad(format!("--env {} is given twice", pair.0)));
                    }
                    options.env.push((pair.0.to_owned(), pair.1.to_owned()));
                    continue;
                }
                _ => return Err(bad(format!("unknown argument {flag:?}"))),
            };
            if value.is_empty() || slot.replace(value.to_owned()).is_some() {
                return Err(bad(format!("{flag} needs one non-empty value")));
            }
        }
        Ok(options)
    }
}

fn shell_name(name: &str) -> bool {
    name.chars().next().is_some_and(|c| !c.is_ascii_digit())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn quoted(value: &str) -> String {
    Value::from(value).to_string()
}

pub fn render(commit: &str, options: &Options, settings: &Value) -> Result<String, String> {
    let secret = options.secret.as_deref().unwrap_or(DEFAULT_SECRET);
    if !plain(secret) {
        return Err(format!(
            "secret name {secret:?} has characters setup refuses"
        ));
    }
    if options.env.iter().any(|(name, _)| name == DEFAULT_SECRET) {
        return Err(format!("--env {DEFAULT_SECRET} is set by --secret"));
    }
    let plugins = plugin_lines(settings)?;
    let plugins = if plugins.is_empty() {
        "true".to_owned()
    } else {
        plugins
    };
    let runner = options
        .runner
        .as_deref()
        .map_or_else(|| DEFAULT_RUNNER.to_owned(), quoted);
    let container = options
        .container
        .as_deref()
        .map(|image| format!("\n    container: {}", quoted(image)))
        .unwrap_or_default();
    let env: String = options
        .env
        .iter()
        .map(|(name, value)| format!("\n          {name}: {}", quoted(value)))
        .collect();
    let values = [
        ("@COMMIT@", commit),
        ("@RUNNER@", runner.as_str()),
        ("@CONTAINER@", container.as_str()),
        ("@ENV@", env.as_str()),
        ("@SECRET@", secret),
        ("@PLUGINS@", plugins.as_str()),
    ];
    let mut out = String::with_capacity(TEMPLATE.len());
    let mut rest = TEMPLATE;
    while let Some(at) = rest.find('@') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        match values.iter().find(|(marker, _)| rest.starts_with(marker)) {
            Some((marker, value)) => {
                out.push_str(value);
                rest = &rest[marker.len()..];
            }
            None => {
                out.push('@');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    Ok(out)
}

pub fn setup(repo: &Path, options: &Options, commit: &str) -> Result<String, String> {
    if commit.is_empty() {
        return Err("this rup was built without a git commit to pin".into());
    }
    let settings = match std::fs::read_to_string(repo.join(".claude/settings.json")) {
        Ok(text) => serde_json::from_str(&text)
            .map_err(|err| format!(".claude/settings.json is not JSON: {err}"))?,
        Err(_) => Value::Null,
    };
    let secret = options.secret.as_deref().unwrap_or(DEFAULT_SECRET);
    let file = render(commit, options, &settings)?;
    let dir = repo.join(".github/workflows");
    std::fs::create_dir_all(&dir)
        .map_err(|err| format!("cannot create {}: {err}", dir.display()))?;
    let path = dir.join("roundup-ci.yml");
    std::fs::write(&path, file).map_err(|err| format!("cannot write {}: {err}", path.display()))?;
    Ok(format!(
        "wrote .github/workflows/roundup-ci.yml pinned to roundup {commit}\n\
         commit and push it, and add the repo secret {secret} (from `claude setup-token`)"
    ))
}

pub fn run(args: &[&str]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let here = std::env::current_dir().map_err(|err| err.to_string())?;
    println!("{}", setup(&here, &options, COMMIT)?);
    Ok(())
}

#[cfg(test)]
mod tests;
