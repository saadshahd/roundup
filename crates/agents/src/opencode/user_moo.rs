use jsonc_parser::{JsonValue, ParseOptions};
use regex::Regex;
use serde_json::Value;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use url::Url;

const CONFIG_FILES: [&str; 2] = ["opencode.json", "opencode.jsonc"];
const PLUGIN_KEYS: [&str; 2] = ["plugins", "plugin"];
const ENTRY_FALLBACKS: [&str; 3] = ["index.ts", "index.js", "opencode/index.ts"];

static MOO_ID_PATTERN: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r#"\bid\s*:\s*["']moo["']"#).ok());

pub(super) fn is_user_managed(var: &impl Fn(&str) -> Option<OsString>, cwd: &Path) -> bool {
    let home = non_empty(var("HOME")).map(PathBuf::from);
    if let Some(file) = non_empty(var("OPENCODE_CONFIG")).map(PathBuf::from)
        && config_file_manages_moo(&file, home.as_deref())
    {
        return true;
    }
    for dir in global_config_dirs(var, home.as_deref()) {
        if config_dir_manages_moo(&dir, home.as_deref()) {
            return true;
        }
    }
    for ancestor in cwd.ancestors() {
        if config_files_in_dir_manage_moo(ancestor, home.as_deref()) {
            return true;
        }
        if config_dir_manages_moo(&ancestor.join(".opencode"), home.as_deref()) {
            return true;
        }
    }
    false
}

fn non_empty(value: Option<OsString>) -> Option<OsString> {
    value.filter(|v| !v.is_empty())
}

fn global_config_dirs(
    var: &impl Fn(&str) -> Option<OsString>,
    home: Option<&Path>,
) -> Vec<PathBuf> {
    if let Some(dir) = non_empty(var("OPENCODE_CONFIG_DIR")) {
        return vec![PathBuf::from(dir)];
    }
    let mut dirs = Vec::new();
    if let Some(xdg) = non_empty(var("XDG_CONFIG_HOME")) {
        dirs.push(PathBuf::from(xdg).join("opencode"));
    } else if let Some(home) = home {
        dirs.push(home.join(".config").join("opencode"));
    }
    if let Some(home) = home {
        dirs.push(home.join(".opencode"));
    }
    dirs
}

fn config_dir_manages_moo(dir: &Path, home: Option<&Path>) -> bool {
    config_files_in_dir_manage_moo(dir, home) || plugins_dir_has_moo(&dir.join("plugins"))
}

fn config_files_in_dir_manage_moo(dir: &Path, home: Option<&Path>) -> bool {
    CONFIG_FILES
        .iter()
        .any(|name| config_file_manages_moo(&dir.join(name), home))
}

fn config_file_manages_moo(file: &Path, home: Option<&Path>) -> bool {
    let Ok(text) = std::fs::read_to_string(file) else {
        return false;
    };
    let Ok(Some(JsonValue::Object(root))) =
        jsonc_parser::parse_to_value(&text, &ParseOptions::default())
    else {
        return false;
    };
    let base = file.parent();
    PLUGIN_KEYS.iter().any(|key| {
        root.get_array(key).is_some_and(|items| {
            items
                .iter()
                .filter_map(plugin_spec)
                .any(|spec| spec_manages_moo(spec, base, home))
        })
    })
}

fn plugin_spec<'a>(entry: &'a JsonValue<'a>) -> Option<&'a str> {
    match entry {
        JsonValue::String(spec) => Some(spec.as_ref()),
        JsonValue::Object(map) => map.get_string("package").map(AsRef::as_ref),
        JsonValue::Array(items) => match items.iter().next() {
            Some(JsonValue::String(spec)) => Some(spec.as_ref()),
            _ => None,
        },
        _ => None,
    }
}

fn spec_manages_moo(raw: &str, base: Option<&Path>, home: Option<&Path>) -> bool {
    let spec = raw.trim();
    if spec.is_empty() {
        return false;
    }
    if spec == "-moo" || spec == "moo" {
        return true;
    }
    if let Some(local) = resolve_local_path(spec, base, home) {
        return dir_is_moo(&local);
    }
    is_moo_package_spec(spec)
}

fn resolve_local_path(spec: &str, base: Option<&Path>, home: Option<&Path>) -> Option<PathBuf> {
    if spec.starts_with("file://") {
        return Url::parse(spec).ok()?.to_file_path().ok();
    }
    if let Some(rest) = spec.strip_prefix("~/") {
        return Some(home?.join(rest));
    }
    if spec == "~" {
        return home.map(Path::to_path_buf);
    }
    if spec.starts_with('/') {
        return Some(PathBuf::from(spec));
    }
    if spec.starts_with("./") || spec.starts_with("../") || spec == "." || spec == ".." {
        return Some(base?.join(spec));
    }
    None
}

fn is_moo_package_spec(spec: &str) -> bool {
    let trimmed = spec.strip_prefix("npm:").unwrap_or(spec);
    let without_subpath = trimmed.split("::path:").next().unwrap_or(trimmed);
    let without_fragment = without_subpath
        .split(['#', '?'])
        .next()
        .unwrap_or(without_subpath)
        .trim_end_matches('/');
    let without_git = without_fragment
        .strip_suffix(".git")
        .unwrap_or(without_fragment);
    if without_git.contains('/') || without_git.contains(':') {
        let last = without_git.rsplit(['/', ':']).next().unwrap_or(without_git);
        let name = strip_version_suffix(last);
        return name.eq_ignore_ascii_case("moo.md");
    }
    let name = strip_version_suffix(without_git);
    name.eq_ignore_ascii_case("moo.md") || name.eq_ignore_ascii_case("moo")
}

fn strip_version_suffix(segment: &str) -> &str {
    segment.split('@').next().unwrap_or(segment)
}

fn plugins_dir_has_moo(dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && dir_is_moo(&path) {
            return true;
        }
        if is_js_or_ts(&path) && file_declares_moo_id(&path) {
            return true;
        }
    }
    false
}

fn is_js_or_ts(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| matches!(ext, "ts" | "js" | "mts" | "mjs"))
}

fn dir_is_moo(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let manifest = std::fs::read_to_string(dir.join("package.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok());
    if let Some(pkg) = manifest.as_ref() {
        if pkg
            .get("name")
            .and_then(Value::as_str)
            .is_some_and(|name| name == "moo.md" || name == "moo")
        {
            return true;
        }
        if let Some(entry) = package_entrypoint(pkg)
            && file_declares_moo_id(&dir.join(entry))
        {
            return true;
        }
    }
    ENTRY_FALLBACKS
        .iter()
        .any(|rel| file_declares_moo_id(&dir.join(rel)))
}

fn package_entrypoint(pkg: &Value) -> Option<&str> {
    if let Some(exports) = pkg.get("exports") {
        match exports {
            Value::String(path) => return Some(path.as_str()),
            Value::Object(map) => {
                if let Some(dot) = map.get(".") {
                    match dot {
                        Value::String(path) => return Some(path.as_str()),
                        Value::Object(cond) => {
                            for key in ["import", "default", "bun", "node"] {
                                if let Some(path) = cond.get(key).and_then(Value::as_str) {
                                    return Some(path);
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    pkg.get("main").and_then(Value::as_str)
}

fn file_declares_moo_id(path: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(path) else {
        return false;
    };
    MOO_ID_PATTERN
        .as_ref()
        .is_some_and(|pattern| pattern.is_match(&text))
}
