//! U8892e: judge the `footprint <pid>` of the App's WebKit content process against the 400 MB bar.

use crate::felt::parse_footprint_mb;

pub const OPENED_EACH: usize = 10;
pub const LIMIT_MB: f64 = 400.0;

pub fn drive_guard(allow_window: Option<&str>, os: &str) -> Result<(), String> {
    if os != "macos" {
        return Err(format!("perf-footprint --drive requires macos, got {os}"));
    }
    if allow_window != Some("1") {
        return Err(
            "perf-footprint --drive opens an App window; set ROUNDUP_ALLOW_WINDOW=1 only after user approval"
                .into(),
        );
    }
    Ok(())
}

/// The exit code (0 within the bar, 1 above it, 2 for an incomplete run) and the line to print.
pub fn judge(printed: &str, pid: u32, agents: usize, terminals: usize) -> (u8, String) {
    if agents < OPENED_EACH || terminals < OPENED_EACH {
        return (
            2,
            format!(
                "opened {agents} Agents and {terminals} Terminals; {OPENED_EACH} of each are required"
            ),
        );
    }
    let Some(mb) = parse_footprint_mb(printed) else {
        return (2, format!("no Footprint figure in footprint {pid} output"));
    };

    (
        u8::from(mb > LIMIT_MB),
        format!("footprint {pid}: {mb:.0} MB"),
    )
}
