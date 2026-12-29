pub(crate) fn engine() -> (&'static str, &'static str) {
    ("agy", "Antigravity")
}

const BUILTIN: [(&str, &str); 1] = [("gemini-4-hydrogen-high", "Gemini 4 Hydrogen (High)")];

#[cfg(not(any(test, feature = "test-support")))]
static LISTING: crate::model_listing::Listing =
    crate::model_listing::Listing::new("agy-models.tsv");

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_READ: std::cell::RefCell<Option<Vec<(String, String)>>> =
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

pub(crate) fn refused_id(lines: &[String]) -> Option<String> {
    lines.iter().find_map(|line| {
        let head = line.split("is not recognized as a known model").next()?;
        if head.len() == line.len() {
            return None;
        }
        let id = head.trim_end().rsplit(char::is_whitespace).next()?;
        (!id.is_empty()).then(|| id.to_owned())
    })
}

pub(crate) fn refuse(id: &str) {
    #[cfg(test)]
    TEST_READ.with(|read| {
        if let Some(list) = read.borrow_mut().as_mut() {
            list.retain(|(own, _)| own != id);
        }
    });
    #[cfg(not(any(test, feature = "test-support")))]
    {
        LISTING.refuse(id);
        let _ = good_read();
    }
    #[cfg(all(feature = "test-support", not(test)))]
    let _ = id;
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
        "sonnet" | "haiku" => Some(("hydrogen", false)),
        "opus" => Some(("neon", true)),
        _ => None,
    }
}

pub(crate) fn is_tier(model: &str) -> bool {
    family(model).is_some()
}

fn is_family_level(model: &str) -> bool {
    ["gemini-4-hydrogen", "gemini-4-neon"].iter().any(|family| {
        let has_xhigh = *family == "gemini-4-neon";
        model
            .strip_prefix(family)
            .and_then(|rest| rest.strip_prefix('-'))
            .is_some_and(|level| {
                matches!(level, "low" | "medium" | "high") || (has_xhigh && level == "xhigh")
            })
    })
}

fn good_read() -> Option<Vec<(String, String)>> {
    #[cfg(test)]
    return TEST_READ.with(|read| read.borrow().clone());
    #[cfg(all(feature = "test-support", not(test)))]
    return std::env::var("ROUNDUP_AGY_LISTED").ok().map(|listed| {
        listed
            .split(',')
            .map(|id| (id.to_owned(), id.to_owned()))
            .collect()
    });
    #[cfg(not(any(test, feature = "test-support")))]
    LISTING.discovered(|| super::launch::BIN.chosen(), parse)
}

fn is_listed(id: &str) -> bool {
    good_read().is_some_and(|read| read.iter().any(|(own, _)| own == id))
}

fn version(id: &str, word: &str) -> Vec<u64> {
    let head = id.split(word).next().unwrap_or_default();
    head.split(|c: char| !c.is_ascii_digit() && c != '.')
        .flat_map(|part| part.split('.'))
        .filter_map(|part| part.parse().ok())
        .collect()
}

fn level_for(tier: &str, effort: Option<&str>, has_xhigh: bool) -> &'static str {
    match effort {
        Some("low") => "low",
        Some("high") => "high",
        Some("xhigh") if has_xhigh => "xhigh",
        Some("xhigh") => "high",
        _ if tier == "haiku" && effort.is_none() => "low",
        _ => "medium",
    }
}

fn pick(tier: &str, effort: Option<&str>, read: &[(String, String)]) -> Option<String> {
    let (word, has_xhigh) = family(tier)?;
    let suffix = format!("-{}", level_for(tier, effort, has_xhigh));
    read.iter()
        .map(|(id, _)| id)
        .filter(|id| id.contains(word) && id.ends_with(&suffix))
        .max_by_key(|id| version(id, word))
        .cloned()
}

pub(crate) fn refusal_exempt(model: &str, effort: Option<&str>) -> bool {
    match good_read() {
        None => is_tier(model) || is_family_level(model),
        Some(read) => is_tier(model) && pick(model, effort, &read).is_some(),
    }
}

pub(super) fn launch_model(model: &str, effort: Option<&str>, chosen: bool) -> Option<String> {
    if !is_tier(model) {
        return (chosen || is_listed(model)).then(|| model.to_owned());
    }
    pick(model, effort, &good_read()?)
}

pub(crate) fn quota_headroom() -> crate::auto_route::Reading {
    crate::auto_route::Reading::unknown(3.0)
}
