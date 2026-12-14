//! CA1, CA7: the Models and Efforts this Adapter offers: the Model the user's `config.toml` names,
//! then a built-in list; read from no process.

use super::launch::codex_home;
use std::ffi::OsString;
use std::path::Path;

/// `(id, label)`: the Engine's own identity.
pub(crate) fn engine() -> (&'static str, &'static str) {
    ("codex", "Codex")
}

const BUILTIN: [(&str, &str); 2] = [("gpt-5-codex", "GPT-5 Codex"), ("gpt-5", "GPT-5")];

/// The values of Codex's `model_reasoning_effort` setting.
const EFFORTS: [(&str, &str); 4] = [
    ("minimal", "Minimal"),
    ("low", "Low"),
    ("medium", "Medium"),
    ("high", "High"),
];

pub(crate) fn models() -> Vec<(String, String)> {
    models_with(|name| std::env::var_os(name))
}

/// CA7: the configured Model first, labelled by its id, then the built-in list without it.
pub(super) fn models_with(var: impl Fn(&str) -> Option<OsString>) -> Vec<(String, String)> {
    let configured = codex_home(&var).and_then(|home| configured(&home.join("config.toml")));
    let builtin = BUILTIN
        .iter()
        .filter(|(id, _)| configured.as_deref() != Some(*id))
        .map(|&(id, label)| (id.to_owned(), label.to_owned()));
    let first = configured.as_ref().map(|id| (id.clone(), id.clone()));
    first.into_iter().chain(builtin).collect()
}

/// The only key of `config.toml` this Adapter reads.
#[derive(serde::Deserialize)]
struct Config {
    model: Option<String>,
}

/// The top-level `model` of `config.toml`; `None` when the file is missing, unreadable,
/// malformed or names none, so the offer never fails for it (P9).
fn configured(file: &Path) -> Option<String> {
    let text = std::fs::read_to_string(file).ok()?;
    let config: Config = toml::from_str(&text).ok()?;
    config.model.filter(|id| !id.trim().is_empty())
}

pub(crate) fn efforts() -> &'static [(&'static str, &'static str)] {
    &EFFORTS
}
