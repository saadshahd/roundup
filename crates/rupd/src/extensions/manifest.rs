//! UA2: `rup-extension.json`, checked before any code runs.

use crate::field::Field;
use std::path::{Component, Path};

use contracts::extension::{Capability, CommandDecl, SettingDecl, SettingKind};
use serde_json::Value;

pub(super) const FILE: &str = "rup-extension.json";
const PERMISSIONS: [&str; 9] = [
    "agents", "todos", "pads", "project", "models", "bus", "ui", "store", "clock",
];

const RESERVED: &str = "ext";

/// MC42: what a single-file action may use, with no manifest to ask for more.
const NARROW: [&str; 3] = ["todos", "pads", "store"];

fn is_single_file(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .is_some_and(|ext| ext == "js" || ext == "mjs")
}

#[derive(Default)]
pub(super) struct Manifest {
    pub name: String,
    pub module: String,
    pub permissions: Vec<String>,
    /// EP5: the capabilities the manifest asks for, in the order of `Capability`, once each.
    pub uses: Vec<Capability>,
    /// EP5: the folder, which keys `$.store` and the `ext:` Actor (EP6); set by the loader.
    pub dir: String,
    /// EP5: what the Daemon granted; set by the loader from the owner's approvals.
    pub granted: Vec<Capability>,
    /// HU9: the settings the manifest declares; an Extension that declares any is on only in the
    /// Projects where the owner turned it on.
    pub settings: Vec<SettingDecl>,
    pub app_wide: bool,
    /// HU10: the one line the page shows under its switch, for what it does.
    pub description: Option<String>,
    /// HU61: the `rup <name> <command>` subcommands the manifest declares.
    pub commands: Vec<CommandDecl>,
    pub version: Option<String>,
    pub value: Option<String>,
}

fn rates_only(line: &str) -> bool {
    let lower = line.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let counted = words.windows(2).any(|pair| match pair {
        [number, unit] => {
            number.chars().all(|c| c.is_ascii_digit()) && matches!(*unit, "call" | "calls")
        }
        _ => false,
    });
    !lower.contains('$')
        && !counted
        && !words.iter().any(|word| {
            matches!(
                *word,
                "cost" | "costs" | "price" | "prices" | "token" | "tokens"
            )
        })
}

/// HU61: the words `rup` takes first, which no Extension that declares commands may be named: each
/// noun of a method, and the commands that are no method.
pub(super) fn rup_nouns() -> Vec<&'static str> {
    macro_rules! wires {
        ([] $($wire:literal: $params:ty => $result:ty, $handler:ident, $role:ident($($tool:tt)*);)*) => {
            vec![$($wire),*]
        };
    }
    contracts::all_methods!(wires)
        .into_iter()
        .filter_map(|wire| wire.split_once('.').map(|(noun, _)| noun))
        .chain(["actions", "do", "help", "data", "events"])
        .collect()
}

/// What changes when the owner saves the manifest or the module; `None` for a folder with no
/// manifest, which is not an Extension.
pub(super) fn fingerprint(folder: &Path) -> Option<String> {
    if is_single_file(folder) {
        let meta = std::fs::metadata(folder).ok()?;
        return Some(format!("file|{:?}|{}", meta.modified().ok(), meta.len()));
    }
    let manifest = std::fs::read(folder.join(FILE)).ok()?;
    let module = serde_json::from_slice::<Value>(&manifest)
        .ok()
        .and_then(|manifest| {
            manifest
                .field("module")
                .as_str()
                .map(|module| folder.join(module))
        })
        .and_then(|module| std::fs::metadata(module).ok())
        .map(|meta| (meta.modified().ok(), meta.len()));
    Some(format!("{}|{module:?}", String::from_utf8_lossy(&manifest)))
}

/// The folder the module runs in, and its manifest, or the cause naming the file and the broken
/// part. A single `.js` file has no manifest and gets the narrow permissions (MC42).
pub(super) fn read(path: &Path) -> Result<(std::path::PathBuf, Manifest), String> {
    if is_single_file(path) {
        let file = path.file_name().unwrap_or_default().to_string_lossy();
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let manifest = Manifest {
            name: stem.into_owned(),
            module: file.into_owned(),
            permissions: NARROW.map(str::to_owned).to_vec(),
            uses: Vec::new(),
            dir: String::new(),
            granted: Vec::new(),
            settings: Vec::new(),
            app_wide: false,
            description: None,
            commands: Vec::new(),
            version: None,
            value: None,
        };
        return Ok((path.parent().unwrap_or(path).to_path_buf(), manifest));
    }
    let manifest = read_folder(path)?;
    Ok((path.to_path_buf(), manifest))
}

fn read_folder(folder: &Path) -> Result<Manifest, String> {
    let folder_name = folder.file_name().unwrap_or_default().to_string_lossy();
    let at = format!("{folder_name}/{FILE}");
    let text = std::fs::read_to_string(folder.join(FILE))
        .map_err(|err| format!("{at}: unreadable: {err}"))?;
    let value: Value =
        serde_json::from_str(&text).map_err(|err| format!("{at}: not JSON: {err}"))?;
    let string = |key: &str| match value.field(key).as_str() {
        Some(text) if !text.is_empty() => Ok(text.to_owned()),
        _ => Err(format!("{at}: \"{key}\" is missing or not a string")),
    };
    let name = string("name")?;
    let mut parts = Path::new(&name).components();
    if !(matches!(parts.next(), Some(std::path::Component::Normal(_))) && parts.next().is_none()) {
        return Err(format!("{at}: \"name\" must be a single folder name"));
    }
    let module = string("module")?;
    let permissions = value
        .field("permissions")
        .as_array()
        .ok_or_else(|| format!("{at}: \"permissions\" is missing or not a list"))?
        .iter()
        .map(|permission| permission.as_str().map(str::to_owned))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| format!("{at}: \"permissions\" holds a non-string"))?;
    if let Some(other) = permissions
        .iter()
        .find(|p| !PERMISSIONS.contains(&p.as_str()))
    {
        return Err(format!(
            "{at}: \"permissions\" lists \"{other}\"; the permissions are {}",
            PERMISSIONS.join(", ")
        ));
    }
    let relative = Path::new(&module);
    let inside = relative.is_relative()
        && relative
            .components()
            .all(|part| matches!(part, Component::Normal(_)));
    let resolved = folder.join(relative).canonicalize().ok();
    let inside = inside
        && resolved.as_ref().is_none_or(|resolved| {
            folder
                .canonicalize()
                .is_ok_and(|folder| resolved.starts_with(folder))
        });
    if !inside {
        return Err(format!(
            "{at}: \"module\" \"{module}\" is outside the Extension's own folder"
        ));
    }
    if name == RESERVED {
        return Err(format!(
            "{at}: \"{RESERVED}\" is a reserved rup name, so no Extension is named it"
        ));
    }
    let commands = commands(&value, &at, &name)?;
    if let Some(listed) = value.get("leaves").filter(|listed| !listed.is_null()) {
        serde_json::from_value::<Vec<String>>(listed.clone())
            .map_err(|_| format!("{at}: \"leaves\" is not a list of text"))?;
    }
    let line = value.field("value").as_str().map(str::to_owned);
    if let Some(line) = line.as_deref().filter(|line| !rates_only(line)) {
        return Err(format!(
            "{at}: \"value\" \"{line}\" holds more than rates and per-call times"
        ));
    }
    Ok(Manifest {
        value: line,
        version: value.field("version").as_str().map(str::to_owned),
        name,
        module,
        permissions,
        uses: uses(&value, &at)?,
        dir: String::new(),
        granted: Vec::new(),
        settings: settings(&value, &at)?,
        app_wide: app_wide(&value, &at)?,
        description: value
            .field("description")
            .as_str()
            .filter(|line| !line.is_empty())
            .map(str::to_owned),
        commands,
    })
}

fn app_wide(manifest: &Value, at: &str) -> Result<bool, String> {
    match manifest.get("scope").filter(|scope| !scope.is_null()) {
        None => Ok(false),
        Some(scope) if scope.as_str() == Some("app") => Ok(true),
        Some(scope) => Err(format!(
            "{at}: \"scope\" is {scope}; the only scope is \"app\""
        )),
    }
}

/// HU61: `commands`, absent for none; each has a name, a one-line summary and its arguments, and the
/// Extension is no built-in `rup` noun.
fn commands(manifest: &Value, at: &str, extension: &str) -> Result<Vec<CommandDecl>, String> {
    let Some(listed) = manifest.get("commands").filter(|listed| !listed.is_null()) else {
        return Ok(Vec::new());
    };
    let decls: Vec<CommandDecl> = serde_json::from_value(listed.clone()).map_err(|err| {
        format!("{at}: \"commands\" is not a list of {{name, summary, args}}: {err}")
    })?;
    if rup_nouns().contains(&extension) {
        return Err(format!(
            "{at}: \"{extension}\" is a built-in rup command, so the Extension cannot add commands under it"
        ));
    }
    for (index, decl) in decls.iter().enumerate() {
        let name = &decl.name;
        let word = !name.is_empty()
            && name
                .split('-')
                .all(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_lowercase()));
        if !word || decls.iter().take(index).any(|before| before.name == *name) {
            return Err(format!(
                "{at}: command \"{name}\" must be lowercase words joined by \"-\", once"
            ));
        }
        if decl.summary.trim().is_empty() || decl.summary.contains('\n') {
            return Err(format!("{at}: command \"{name}\" needs a one-line summary"));
        }
    }
    Ok(decls)
}

/// HU9: `settings`, absent for none; each entry has a name, a label, a type and a default of that
/// type, and a `choice` lists its choices, with the default among them.
fn settings(manifest: &Value, at: &str) -> Result<Vec<SettingDecl>, String> {
    let Some(listed) = manifest.get("settings").filter(|listed| !listed.is_null()) else {
        return Ok(Vec::new());
    };
    let decls: Vec<SettingDecl> = serde_json::from_value(listed.clone()).map_err(|err| {
        format!("{at}: \"settings\" is not a list of {{name, label, type, default}}: {err}")
    })?;
    for (index, decl) in decls.iter().enumerate() {
        let name = &decl.name;
        if decl.name.is_empty() || decls.iter().take(index).any(|before| before.name == *name) {
            return Err(format!(
                "{at}: setting \"{name}\" has no name or repeats one"
            ));
        }
        if name == "on" {
            return Err(format!(
                "{at}: setting \"on\" is taken: the Extension's own switch is its on and off"
            ));
        }
        if let Err(cause) = check_value(decl, &decl.default) {
            return Err(format!("{at}: setting \"{name}\" default: {cause}"));
        }
        if let Some(when) = &decl.when {
            let other = decls.iter().find(|other| other.name == when.setting);
            match other {
                Some(other) if other.name != *name => {
                    if let Err(cause) = check_value(other, &when.equals) {
                        return Err(format!("{at}: setting \"{name}\" when: {cause}"));
                    }
                }
                _ => {
                    return Err(format!(
                        "{at}: setting \"{name}\" applies only while \"{}\" has a value, which is no other setting it declares",
                        when.setting
                    ));
                }
            }
        }
    }
    Ok(decls)
}

/// HU9: `value` is what `decl`'s type takes, or why not.
pub(super) fn check_value(decl: &SettingDecl, value: &Value) -> Result<(), String> {
    match decl.kind {
        SettingKind::Bool if value.is_boolean() => Ok(()),
        SettingKind::Bool => Err("must be true or false".into()),
        SettingKind::Count if value.as_u64().is_some_and(|n| u32::try_from(n).is_ok()) => Ok(()),
        SettingKind::Count => Err("must be a whole number of 0 or more".into()),
        SettingKind::Text | SettingKind::Secret | SettingKind::Command if value.is_string() => {
            Ok(())
        }
        SettingKind::Text | SettingKind::Secret | SettingKind::Command => {
            Err("must be text".into())
        }
        SettingKind::Headers if value.as_object().is_some_and(serde_json::Map::is_empty) => Ok(()),
        SettingKind::Headers => Err("must be {}: the user sets each header in the App".into()),
        SettingKind::Choice => {
            let choices = decl.choices.as_deref().unwrap_or_default();
            match value.as_str() {
                Some(text) if choices.iter().any(|choice| choice == text) => Ok(()),
                _ => Err(format!("must be one of {}", choices.join(", "))),
            }
        }
    }
}

/// `uses`, absent for none. A name this roundup does not know asks for nothing it can grant: the
/// interface only grows, so a newer manifest still loads.
fn uses(manifest: &Value, at: &str) -> Result<Vec<Capability>, String> {
    let Some(listed) = manifest.get("uses").filter(|listed| !listed.is_null()) else {
        return Ok(Vec::new());
    };
    let listed = listed
        .as_array()
        .ok_or_else(|| format!("{at}: \"uses\" is not a list"))?;
    let mut asked = std::collections::BTreeSet::new();
    for item in listed {
        let name = item
            .as_str()
            .ok_or_else(|| format!("{at}: \"uses\" holds a non-string"))?;
        if let Ok(capability) = serde_json::from_value(Value::from(name)) {
            asked.insert(capability);
        }
    }
    Ok(asked.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_with(settings: &Value) -> Result<Manifest, String> {
        let dir = tempfile::tempdir().unwrap();
        let manifest = serde_json::json!({
            "name": "x", "module": "i.js", "permissions": [], "settings": settings,
        });
        std::fs::write(dir.path().join(FILE), manifest.to_string()).unwrap();
        read_folder(dir.path())
    }

    #[test]
    fn hu9_a_setting_named_on_is_refused_naming_it() {
        let cause = read_with(&serde_json::json!([
            {"name": "on", "label": "x", "type": "bool", "default": false}
        ]))
        .err()
        .unwrap();
        assert!(cause.contains("setting \"on\""), "{cause}");
    }

    #[test]
    fn hu10_a_when_names_another_setting_and_a_value_it_takes() {
        let mode = serde_json::json!({"name": "mode", "label": "M", "type": "choice", "default": "a", "choices": ["a", "b"]});
        let with = |when: Value| {
            read_with(&serde_json::json!([
                mode,
                {"name": "cap", "label": "C", "type": "count", "default": 1, "when": when},
            ]))
        };
        let kept = with(serde_json::json!({"setting": "mode", "equals": "b"})).unwrap();
        assert_eq!(kept.settings[1].when.as_ref().unwrap().setting, "mode");
        for bad in [
            serde_json::json!({"setting": "cap", "equals": 1}),
            serde_json::json!({"setting": "nothing", "equals": "b"}),
            serde_json::json!({"setting": "mode", "equals": "c"}),
        ] {
            assert!(with(bad).is_err());
        }
    }
}
