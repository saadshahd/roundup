pub(crate) fn engine() -> (&'static str, &'static str) {
    ("opencode", "OpenCode")
}

const BUILTIN: [(&str, &str); 1] = [("opencode/big-pickle", "Big Pickle")];

#[cfg(not(any(test, feature = "test-support")))]
static LISTING: crate::model_listing::Listing =
    crate::model_listing::Listing::new("opencode-models.tsv");

pub(crate) fn models() -> Vec<(String, String)> {
    #[cfg(not(any(test, feature = "test-support")))]
    if let Some(read) = LISTING.discovered(|| super::launch::BIN.chosen(), parse) {
        return read;
    }
    builtin()
}

pub(crate) fn why_short() -> String {
    #[cfg(not(any(test, feature = "test-support")))]
    return LISTING.why_short();
    #[cfg(any(test, feature = "test-support"))]
    String::new()
}

fn builtin() -> Vec<(String, String)> {
    BUILTIN
        .iter()
        .map(|&(id, label)| (id.to_owned(), label.to_owned()))
        .collect()
}

#[cfg_attr(any(test, feature = "test-support"), allow(dead_code))]
pub(super) fn parse(output: &str) -> Option<Vec<(String, String)>> {
    let mut models: Vec<(String, String)> = Vec::new();
    for line in output.lines().map(str::trim) {
        let listed = line.split_once('/').is_some_and(|(provider, model)| {
            !provider.is_empty() && !model.is_empty() && !line.contains(char::is_whitespace)
        });
        if listed && !models.iter().any(|(id, _)| id == line) {
            models.push((line.to_owned(), line.to_owned()));
        }
    }
    (!models.is_empty()).then_some(models)
}

pub(crate) fn is_free(model: &str) -> bool {
    model.ends_with("-free")
}

pub(crate) const GO_PREFIX: &str = "opencode-go/";

pub(crate) fn quota_headroom() -> crate::auto_route::Reading {
    crate::auto_route::Reading::unknown(1.0)
}

pub(crate) fn unlisted_provider(model: &str, offered: &[&str]) -> Option<String> {
    let (provider, _) = model.split_once('/')?;
    let mut providers: Vec<&str> = Vec::new();
    for id in offered {
        let listed = id.split_once('/').map_or(*id, |(listed, _)| listed);
        if listed == provider {
            return None;
        }
        if !providers.contains(&listed) {
            providers.push(listed);
        }
    }
    Some(format!(
        "provider {provider:?} lists no Model; providers listed: {}",
        providers.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use crate::model_listing::Offer;

    #[test]
    fn rc10262b_an_unlisted_model_names_why_the_list_is_short() {
        let mut read = Offer::default();
        assert!(read.why_short().contains("the read has not ended"));
        read.record(Err("it did not answer within 2s".to_owned()));
        let why = read.why_short();
        assert!(
            why.starts_with("the list is the built-in stand-in: opencode models was not read (")
        );
        assert!(why.contains("did not answer"));
    }
}
