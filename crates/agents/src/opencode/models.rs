//! OA1: the Models this Adapter offers: what `opencode models` lists, else a built-in one.

/// `(id, label)`: the Engine's own identity.
pub(crate) fn engine() -> (&'static str, &'static str) {
    ("opencode", "OpenCode")
}

/// `(id, label)`: stands in until a read names others, and when none can be read.
const BUILTIN: [(&str, &str); 1] = [("opencode/big-pickle", "Big Pickle")];

#[cfg(not(any(test, feature = "test-support")))]
static LISTING: crate::model_listing::Listing = crate::model_listing::Listing::new();

/// OA1: the Models offered. Never reads the vendor on the caller's path: the first call starts
/// the one background read, and a call before it ends sees the built-in list.
pub(crate) fn models() -> Vec<(String, String)> {
    #[cfg(not(any(test, feature = "test-support")))]
    if let Some(read) = LISTING.discovered(super::launch::env_bin, parse) {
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

/// OA1: each `provider/model` line of `opencode models`' output, once; anything else (a banner,
/// a blank, a line with a space) is dropped. `None` when it names nothing, so the built-in list
/// stays in force.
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

pub(crate) fn quota_headroom() -> crate::auto_route::QuotaHeadroom {
    crate::auto_route::QuotaHeadroom {
        remaining_pct: 100.0,
        resets_at: i64::MAX,
        cost_weight: 1.0,
    }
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

    #[test]
    fn rc10262b_a_failed_reread_keeps_the_last_good_list() {
        let mut read = Offer::default();
        let list = vec![("a/b".to_owned(), "a/b".to_owned())];
        read.record(Ok(list.clone()));
        read.record(Err("timeout".to_owned()));
        assert_eq!(read.good, Some(list));
        assert!(read.why_short().is_empty());
    }
}
