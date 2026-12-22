pub(crate) fn engine() -> (&'static str, &'static str) {
    ("agy", "Antigravity")
}

const BUILTIN: [(&str, &str); 1] = [("gemini-4-hydrogen-high", "Gemini 4 Hydrogen (High)")];

#[cfg(not(any(test, feature = "test-support")))]
static LISTING: crate::model_listing::Listing =
    crate::model_listing::Listing::new("agy-models.tsv");

#[cfg(test)]
thread_local! {
    pub(super) static TEST_READ: std::cell::RefCell<Option<Vec<(String, String)>>> =
        const { std::cell::RefCell::new(None) };
}

pub(crate) fn models() -> Vec<(String, String)> {
    #[cfg(test)]
    if let Some(read) = TEST_READ.with(|read| read.borrow().clone()) {
        return read;
    }
    #[cfg(not(any(test, feature = "test-support")))]
    if let Some(read) = LISTING.discovered(|| super::launch::BIN.chosen(), parse) {
        return read;
    }
    BUILTIN
        .iter()
        .map(|&(id, label)| (id.to_owned(), label.to_owned()))
        .collect()
}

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

fn family(tier: &str) -> Option<(&'static str, bool)> {
    match tier {
        "sonnet" => Some(("gemini-4-hydrogen", false)),
        "opus" => Some(("gemini-4-neon", true)),
        "haiku" => Some(("gemini-3.8-flash", false)),
        _ => None,
    }
}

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

fn is_listed(id: &str) -> bool {
    #[cfg(test)]
    return TEST_READ.with(|read| {
        read.borrow()
            .as_ref()
            .is_some_and(|read| read.iter().any(|(own, _)| own == id))
    });
    #[cfg(all(feature = "test-support", not(test)))]
    return std::env::var("ROUNDUP_AGY_LISTED")
        .is_ok_and(|listed| listed.split(',').any(|own| own == id));
    #[cfg(not(any(test, feature = "test-support")))]
    LISTING
        .discovered(|| super::launch::BIN.chosen(), parse)
        .is_some_and(|read| read.iter().any(|(own, _)| own == id))
}

pub(super) fn launch_model(model: &str, effort: Option<&str>, chosen: bool) -> Option<String> {
    let Some((family, has_xhigh)) = family(model) else {
        return (chosen || is_listed(model)).then(|| model.to_owned());
    };
    let level = match effort {
        Some("low") => "low",
        Some("high") => "high",
        Some("xhigh") if has_xhigh => "xhigh",
        Some("xhigh") => "high",
        _ => "medium",
    };
    let id = format!("{family}-{level}");
    is_listed(&id).then_some(id)
}

pub(crate) fn quota_headroom() -> crate::auto_route::Reading {
    crate::auto_route::Reading::unknown(3.0)
}
