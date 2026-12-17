//! AY1: the Models this Adapter offers: what `agy models` lists, else a built-in one.

/// `(id, label)`: the Engine's own identity.
pub(crate) fn engine() -> (&'static str, &'static str) {
    ("agy", "Antigravity")
}

/// `(id, label)`: stands in until a read names others, and when none can be read.
const BUILTIN: [(&str, &str); 1] = [("gemini-4-hydrogen-high", "Gemini 4 Hydrogen (High)")];

#[cfg(not(any(test, feature = "test-support")))]
static LISTING: crate::model_listing::Listing =
    crate::model_listing::Listing::new("agy-models.tsv");

#[cfg(test)]
thread_local! {
    pub(super) static TEST_READ: std::cell::RefCell<Option<Vec<(String, String)>>> =
        const { std::cell::RefCell::new(None) };
}

/// AY1: the Models offered. Never reads the vendor on the caller's path: the first call starts
/// the one background read, and a call before it ends sees the built-in list.
pub(crate) fn models() -> Vec<(String, String)> {
    #[cfg(test)]
    if let Some(read) = TEST_READ.with(|read| read.borrow().clone()) {
        return read;
    }
    #[cfg(not(any(test, feature = "test-support")))]
    if let Some(read) = LISTING.discovered(super::launch::env_bin, parse) {
        return read;
    }
    BUILTIN
        .iter()
        .map(|&(id, label)| (id.to_owned(), label.to_owned()))
        .collect()
}

/// AY1: each `<id><TAB><label>` line of `agy models`' output, once; a banner (`Fetching…`), a
/// blank or a line without a tab is dropped. `None` when it names nothing, so the built-in list
/// stays in force.
#[cfg_attr(any(test, feature = "test-support"), allow(dead_code))]
pub(super) fn parse(output: &str) -> Option<Vec<(String, String)>> {
    let mut models: Vec<(String, String)> = Vec::new();
    for line in output.lines() {
        let Some((id, label)) = line.split_once('\t') else {
            continue;
        };
        let (id, label) = (id.trim(), label.trim());
        let listed = !id.is_empty() && !label.is_empty() && !id.contains(char::is_whitespace);
        if listed && !models.iter().any(|(own, _)| own == id) {
            models.push((id.to_owned(), label.to_owned()));
        }
    }
    (!models.is_empty()).then_some(models)
}

/// AY5: the Gemini family a tier name starts, and whether it has an `xhigh` level.
fn family(tier: &str) -> Option<(&'static str, bool)> {
    match tier {
        "sonnet" => Some(("gemini-4-hydrogen", false)),
        "opus" => Some(("gemini-4-neon", true)),
        "haiku" => Some(("gemini-3.8-flash", false)),
        _ => None,
    }
}

/// AY5: whether `model` is a tier name this Adapter starts as a Gemini model.
pub(crate) fn is_tier(model: &str) -> bool {
    family(model).is_some()
}

pub(crate) fn is_family_level(model: &str) -> bool {
    ["gemini-4-hydrogen", "gemini-4-neon", "gemini-3.8-flash"]
        .iter()
        .any(|family| {
            let has_xhigh = *family == "gemini-4-neon";
            model
                .strip_prefix(family)
                .and_then(|rest| rest.strip_prefix('-'))
                .is_some_and(|level| {
                    matches!(level, "low" | "medium" | "high") || (has_xhigh && level == "xhigh")
                })
        })
}

/// AY21: whether the read of `agy models` has ended and listed `id`; the built-in stand-in never
/// counts.
fn is_listed(id: &str) -> bool {
    #[cfg(test)]
    if let Some(read) = TEST_READ.with(|read| read.borrow().clone()) {
        return read.iter().any(|(listed, _)| listed == id);
    }
    #[cfg(not(any(test, feature = "test-support")))]
    if let Some(read) = LISTING.discovered(super::launch::env_bin, parse) {
        return read.iter().any(|(listed, _)| listed == id);
    }
    let _ = id;
    false
}

/// AY21: the `--model` a launch carries, or none. A tier name, and a built-in id nobody chose
/// (`chosen` false), ride only once the read listed the id; any other id passes as given (AY15).
pub(super) fn model_arg(model: &str, effort: Option<&str>, chosen: bool) -> Option<String> {
    let id = launch_model(model, effort);
    let guessed =
        is_tier(model) || (!chosen && BUILTIN.iter().any(|&(built_in, _)| built_in == id));
    (!guessed || is_listed(&id)).then_some(id)
}

/// AY5: the id `--model` carries: a tier name becomes its Gemini id with the level of `effort`
/// (the nearest lower one the family lists, `medium` when none was resolved); any other id
/// passes through as given.
pub(super) fn launch_model(model: &str, effort: Option<&str>) -> String {
    let Some((family, has_xhigh)) = family(model) else {
        return model.to_owned();
    };
    let level = match effort {
        Some("low") => "low",
        Some("high") => "high",
        Some("xhigh") if has_xhigh => "xhigh",
        Some("xhigh") => "high",
        _ => "medium",
    };
    format!("{family}-{level}")
}

pub(crate) fn quota_headroom() -> crate::auto_route::Reading {
    crate::auto_route::Reading::unknown(3.0)
}
