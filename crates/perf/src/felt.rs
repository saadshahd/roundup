use crate::budget::{Budget, Miss};

pub const APP_OBSERVED: [&str; 1] = ["webview_footprint_mb"];

const EPSILON: f64 = 1e-9;

pub fn echo_over_plain(daemon_p95_ms: f64, plain_p95_ms: f64, budget: &Budget) -> Option<Miss> {
    let limit = budget.limit?;

    (daemon_p95_ms - plain_p95_ms > limit + EPSILON).then_some(Miss::OverLimit { limit })
}

pub fn parse_footprint_mb(printed: &str) -> Option<f64> {
    printed.lines().find_map(|line| {
        let mut words = line.split_once("Footprint:")?.1.split_whitespace();
        let value: f64 = words.next()?.parse().ok()?;
        let per_mb = match words.next()? {
            "KB" => 1.0 / 1024.0,
            "MB" => 1.0,
            "GB" => 1024.0,
            _ => return None,
        };

        Some(value * per_mb)
    })
}

pub fn webview_over_limit(printed: &str, budget: &Budget) -> Result<Option<Miss>, String> {
    let mb = parse_footprint_mb(printed).ok_or("no Footprint figure in the footprint output")?;

    Ok(budget
        .limit
        .filter(|&limit| mb > limit)
        .map(|limit| Miss::OverLimit { limit }))
}
