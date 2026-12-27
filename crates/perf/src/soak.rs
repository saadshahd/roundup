use std::time::Duration;

use serde_json::{Value, json};

use crate::felt::parse_footprint_mb;

pub const TICK: Duration = Duration::from_secs(1);
pub const PRINTING: usize = 4;
pub const KIB_EACH_SECOND: usize = 8;
pub const SHOWN_SECONDS: u64 = 3;

#[derive(Debug, PartialEq, Eq)]
pub struct Turn {
    pub shows: Option<usize>,
    pub sampled_minute: Option<u64>,
}

pub fn turns(minutes: u64, terminals: usize) -> impl Iterator<Item = Turn> {
    let nth = move |second: u64| {
        usize::try_from(second / SHOWN_SECONDS)
            .ok()?
            .checked_rem(terminals)
    };

    (0..=minutes * 60).map(move |second| Turn {
        shows: second
            .is_multiple_of(SHOWN_SECONDS)
            .then(|| nth(second))
            .flatten(),
        sampled_minute: second.is_multiple_of(60).then_some(second / 60),
    })
}

pub fn sample(
    minute: u64,
    elapsed: Duration,
    app: &str,
    web: &str,
    daemon: &str,
) -> Result<Value, String> {
    let megabytes = |name: &str, printed: &str| {
        parse_footprint_mb(printed)
            .ok_or_else(|| format!("minute {minute}: no Footprint figure for the {name}"))
    };

    Ok(json!({
        "minute": minute,
        "elapsed_s": elapsed.as_secs(),
        "app_mb": megabytes("App", app)?,
        "web_mb": megabytes("web view", web)?,
        "daemon_mb": megabytes("Daemon", daemon)?,
    }))
}
