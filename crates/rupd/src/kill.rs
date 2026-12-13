use jiff::{civil::Date, tz::TimeZone};

pub(crate) fn starts_at(date: &str) -> Option<i64> {
    let day: Date = date.parse().ok()?;
    let start = day.to_zoned_datetime(TimeZone::system()).ok()?;
    Some(start.timestamp().as_millisecond())
}
