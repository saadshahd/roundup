mod store;
pub use store::record_in;

use std::sync::Mutex;

use rusqlite::Connection;

pub struct Touches {
    db: Mutex<Connection>,
}

#[cfg(test)]
mod tests;

pub fn now_ms() -> i64 {
    let millis = time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000;
    i64::try_from(millis).unwrap_or(i64::MAX)
}
